//! Bao tri chunk store (docs/ke-hoach-delta-sync.md, P6).
//!
//! - `collect`: xoa negotiation het han, roi xoa blob mo coi qua an han. Mot
//!   blob chi bi xoa khi `ref_count = 0` VA khong con hang `version_chunks`/
//!   `file_chunks`/`negotiation_chunks` nao tro toi no (phong khi `ref_count`
//!   lech).
//! - Xoa hang DB truoc, object sau: `put` dong thoi thay khong co hang se ghi
//!   lai object va hang moi. Object khong xoa duoc (disk loi) thanh mo coi va
//!   duoc `reconcile` don sau.
//! - `reconcile`: tinh lai `ref_count`/`orphaned_at` tu cac manifest, va xoa
//!   object duoi `chunks/` khong co hang `blobs` tren dung disk do, cu hon an han
//!   (object moi ghi chua kip co hang thi con tre hon an han).
use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime};

use laravel::db;
use laravel::stream::TryStreamExt;
use laravel::time::{Timestamp, ToSpan};

use crate::services::chunk_store::{chunk_path, is_valid_hash};
use crate::services::file_disk;

const BATCH: i64 = 500;
const CHUNKS_DIR: &str = "chunks";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GcReport {
    pub deleted_blobs: u64,
    pub expired_negotiations: u64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Hang `blobs` co `ref_count`/`orphaned_at` sai da duoc sua.
    pub fixed_counts: u64,
    /// Object duoi `chunks/` khong co hang `blobs` da bi xoa.
    pub orphan_objects: u64,
}

fn cutoff(grace_hours: i64) -> laravel::Result<Timestamp> {
    let now: Timestamp = laravel::now().into();
    now.checked_sub(grace_hours.max(0).hours())
        .map_err(|err| laravel::Error::msg(format!("cannot compute chunk GC cutoff: {err}")))
}

pub struct ChunkGc;

impl ChunkGc {
    pub async fn collect(grace_hours: i64) -> laravel::Result<GcReport> {
        let now: Timestamp = laravel::now().into();
        let expired_negotiations = db::query!("DELETE FROM chunk_negotiations WHERE expires_at < {now}")
            .update()
            .await?;

        let cutoff = cutoff(grace_hours)?;
        let mut deleted_blobs = 0;
        let batch = BATCH;
        loop {
            let rows = db::query!(
                "DELETE FROM blobs b WHERE b.ref_count = 0 AND b.hash IN ( \
                   SELECT x.hash FROM blobs x WHERE x.ref_count = 0 AND x.orphaned_at < {cutoff} \
                   AND NOT EXISTS (SELECT 1 FROM version_chunks v WHERE v.chunk_hash = x.hash) \
                   AND NOT EXISTS (SELECT 1 FROM file_chunks f WHERE f.chunk_hash = x.hash) \
                   AND NOT EXISTS (SELECT 1 FROM negotiation_chunks n WHERE n.chunk_hash = x.hash) \
                   LIMIT {batch}) \
                 RETURNING b.hash, b.disk_id, b.storage_path"
            )
            .select()
            .await?;
            for row in &rows {
                let disk_id: Option<u64> = row.try_get("disk_id")?;
                let path: String = row.try_get("storage_path")?;
                if let Err(err) = file_disk::delete(disk_id, &path).await {
                    tracing::warn!(path = %path, error = %err, "chunk GC could not delete the object; reconcile will retry");
                }
            }
            deleted_blobs += rows.len() as u64;
            // `b.ref_count = 0` o cau ngoai duoc kiem lai sau khi cho khoa hang:
            // `retain` dong thoi (dang giu khoa) thang, blob khong bi xoa.
            if (rows.len() as i64) < batch {
                break;
            }
        }
        Ok(GcReport {
            deleted_blobs,
            expired_negotiations,
        })
    }

    pub async fn reconcile(grace_hours: i64) -> laravel::Result<ReconcileReport> {
        let fixed_counts = Self::fix_counts().await?;
        let orphan_objects = Self::delete_orphan_objects(grace_hours).await?;
        Ok(ReconcileReport {
            fixed_counts,
            orphan_objects,
        })
    }

    async fn fix_counts() -> laravel::Result<u64> {
        let now: Timestamp = laravel::now().into();
        db::query!(
            "UPDATE blobs b SET ref_count = r.n, \
               orphaned_at = CASE WHEN r.n = 0 THEN COALESCE(b.orphaned_at, {now}) ELSE NULL END, \
               updated_at = {now} \
             FROM (SELECT x.hash, \
                     (SELECT COUNT(*) FROM version_chunks v WHERE v.chunk_hash = x.hash) \
                   + (SELECT COUNT(*) FROM file_chunks f WHERE f.chunk_hash = x.hash) AS n \
                   FROM blobs x) r \
             WHERE r.hash = b.hash AND (b.ref_count <> r.n \
               OR (r.n = 0 AND b.orphaned_at IS NULL) OR (r.n > 0 AND b.orphaned_at IS NOT NULL))"
        )
        .update()
        .await
    }

    /// Disk dang dung duoc: `None` (Default_Disk) va cac disk khac dang bat,
    /// khong offline. Tra kem id cua Default_Disk (hang `blobs` tro toi no
    /// tinh la `None`).
    async fn disks() -> laravel::Result<(Vec<Option<u64>>, Option<u64>)> {
        let rows = db::query!(
            "SELECT id, is_default FROM storage_disks WHERE is_enabled = true AND health_status <> 'offline'"
        )
        .select()
        .await?;
        let mut disks = vec![None];
        let mut default_id = None;
        for row in &rows {
            let id: u64 = row.try_get("id")?;
            if row.try_get::<bool>("is_default")? {
                default_id = Some(id);
            } else {
                disks.push(Some(id));
            }
        }
        Ok((disks, default_id))
    }

    async fn delete_orphan_objects(grace_hours: i64) -> laravel::Result<u64> {
        let grace = Duration::from_secs(grace_hours.max(0) as u64 * 3600);
        let old_before = SystemTime::now().checked_sub(grace).unwrap_or(SystemTime::UNIX_EPOCH);
        let (disks, default_id) = Self::disks().await?;
        let mut deleted = 0;
        for disk_id in disks {
            let disk = match file_disk::disk_for(disk_id).await {
                Ok(disk) => disk,
                Err(err) => {
                    tracing::warn!(?disk_id, error = %err, "chunk reconcile skipped a disk");
                    continue;
                }
            };
            if !disk.directory_exists(CHUNKS_DIR).await.unwrap_or(false) {
                continue;
            }
            let mut by_hash: HashMap<String, String> = HashMap::new();
            let mut listing = disk.all_files(CHUNKS_DIR);
            while let Some(path) = listing.try_next().await? {
                let hash = path.rsplit('/').next().unwrap_or_default();
                if is_valid_hash(hash) && chunk_path(hash) == path {
                    by_hash.insert(hash.to_string(), path);
                }
            }
            let hashes: Vec<String> = by_hash.keys().cloned().collect();
            for batch in hashes.chunks(BATCH as usize) {
                let owned = Self::hashes_on(batch, disk_id, default_id).await?;
                for hash in batch.iter().filter(|hash| !owned.contains(*hash)) {
                    let path = &by_hash[hash];
                    let modified = disk.last_modified(path).await.ok().flatten();
                    if modified.is_some_and(|at| at < old_before) {
                        file_disk::delete(disk_id, path).await?;
                        deleted += 1;
                    }
                }
            }
        }
        Ok(deleted)
    }

    /// Hash trong `batch` co hang `blobs` nam tren `disk_id`.
    async fn hashes_on(
        batch: &[String],
        disk_id: Option<u64>,
        default_id: Option<u64>,
    ) -> laravel::Result<HashSet<String>> {
        let rows = db::query!("SELECT hash, disk_id FROM blobs WHERE hash IN ({...batch})")
            .select()
            .await?;
        let mut owned = HashSet::new();
        for row in &rows {
            let mut on: Option<u64> = row.try_get("disk_id")?;
            if on.is_some() && on == default_id {
                on = None;
            }
            if on == disk_id {
                owned.insert(row.try_get("hash")?);
            }
        }
        Ok(owned)
    }
}
