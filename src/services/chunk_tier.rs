//! Phan tang lanh cho chunk store (docs/ke-hoach-delta-sync.md, P6).
//!
//! Blob chi thuoc phien ban cu (khong co hang `file_chunks`), dang tren disk
//! `hot`, khong doc trong `cold_after_days` ngay, duoc chuyen sang disk `cold`
//! dau tien dang bat, ghi duoc va online. Cung cach copy-verify-switch cua
//! `disk_migration`: ghi ban dich, doc lai so tung byte, doi `disk_id` chi khi
//! hang van con o disk nguon, roi moi xoa ban nguon. Doc blob lanh van chay
//! binh thuong qua `ChunkStore::get`.
use laravel::db;
use laravel::time::{Timestamp, ToSpan};

use crate::services::chunk_store::decode;
use crate::services::file_disk;
use crate::services::file_versions::hash_content;

pub const TIER_HOT: &str = "hot";
pub const TIER_COLD: &str = "cold";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TierReport {
    pub moved: u64,
    pub failed: u64,
}

struct Candidate {
    hash: String,
    disk_id: Option<u64>,
    path: String,
    encoding: String,
}

pub struct ChunkTiering;

impl ChunkTiering {
    /// Disk `cold` dung duoc (id nho nhat), neu co. Default_Disk khong bao gio
    /// la dich (blob `disk_id = NULL` nam tren no).
    pub async fn cold_disk() -> laravel::Result<Option<u64>> {
        let cold = TIER_COLD;
        db::query!(
            "SELECT id FROM storage_disks WHERE tier = {cold} AND is_enabled = true \
             AND is_default = false AND read_only = false AND health_status = 'online' ORDER BY id LIMIT 1"
        )
        .scalar::<u64>()
        .await
    }

    /// Chuyen toi da `limit` blob. Khong co disk `cold` thi khong lam gi.
    pub async fn run(cold_after_days: i64, limit: i64) -> laravel::Result<TierReport> {
        let Some(cold) = Self::cold_disk().await? else {
            return Ok(TierReport::default());
        };
        let now: Timestamp = laravel::now().into();
        let cutoff = now
            .checked_sub((cold_after_days.max(0) * 24).hours())
            .map_err(|err| laravel::Error::msg(format!("cannot compute chunk tier cutoff: {err}")))?;
        let hot = TIER_HOT;
        let rows = db::query!(
            "SELECT b.hash, b.disk_id, b.storage_path, b.encoding FROM blobs b \
             LEFT JOIN storage_disks d ON d.id = b.disk_id \
             WHERE b.ref_count > 0 AND (b.disk_id IS NULL OR d.tier = {hot}) \
             AND COALESCE(b.last_read_at, b.created_at) < {cutoff} \
             AND NOT EXISTS (SELECT 1 FROM file_chunks f WHERE f.chunk_hash = b.hash) \
             ORDER BY COALESCE(b.last_read_at, b.created_at) LIMIT {limit}"
        )
        .select()
        .await?;

        let mut report = TierReport::default();
        for row in &rows {
            let candidate = Candidate {
                hash: row.try_get("hash")?,
                disk_id: row.try_get("disk_id")?,
                path: row.try_get("storage_path")?,
                encoding: row.try_get("encoding")?,
            };
            match Self::move_blob(&candidate, cold).await {
                Ok(true) => report.moved += 1,
                Ok(false) => {}
                Err(err) => {
                    report.failed += 1;
                    tracing::warn!(hash = %candidate.hash, error = %err, "moving a chunk to the cold tier failed");
                }
            }
        }
        Ok(report)
    }

    /// `Ok(false)`: hang da doi (bi GC hoac da chuyen) trong luc copy, bo qua.
    async fn move_blob(blob: &Candidate, cold: u64) -> laravel::Result<bool> {
        let stored = file_disk::get(blob.disk_id, &blob.path)
            .await
            .map_err(|err| err.into_laravel())?;
        let intact = decode(stored.clone(), &blob.encoding).is_some_and(|bytes| hash_content(&bytes) == blob.hash);
        if !intact {
            return Err(laravel::Error::msg(format!("chunk {} is corrupted", blob.hash)));
        }

        let target = Some(cold);
        file_disk::put(target, &blob.path, stored.clone())
            .await
            .map_err(|err| err.into_laravel())?;
        let copied = file_disk::get(target, &blob.path)
            .await
            .map_err(|err| err.into_laravel())?;
        if copied != stored {
            file_disk::delete(target, &blob.path).await?;
            return Err(laravel::Error::msg(format!(
                "copy of chunk {} does not match",
                blob.hash
            )));
        }

        let now: Timestamp = laravel::now().into();
        let (hash, source) = (&blob.hash, blob.disk_id);
        let switched = db::query!(
            "UPDATE blobs SET disk_id = {cold}, updated_at = {now} \
             WHERE hash = {hash} AND disk_id IS NOT DISTINCT FROM {source}"
        )
        .update()
        .await?;
        if switched == 0 {
            file_disk::delete(target, &blob.path).await?;
            return Ok(false);
        }
        file_disk::delete(source, &blob.path).await?;
        Ok(true)
    }
}
