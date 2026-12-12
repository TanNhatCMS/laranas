//! Bao tri chunk store va nhat ky `changes` (docs/ke-hoach-delta-sync.md, P6).
//! Lich chay o `console::schedule`; cau hinh o `SyncConfig`.
use laravel::queue::{Queueable, job};

use crate::config::SyncConfig;
use crate::services::changes::Changes;
use crate::services::chunk_gc::ChunkGc;
use crate::services::chunk_tier::ChunkTiering;

/// So blob toi da chuyen sang disk `cold` moi lan chay.
pub const TIER_BATCH: i64 = 1000;

/// Hang ngay: xoa negotiation het han, blob mo coi qua an han, `changes` cu.
#[derive(Queueable)]
pub struct ChunkGcJob;

#[job]
impl ChunkGcJob {
    pub async fn handle(self) -> laravel::Result<()> {
        let config = SyncConfig::current();
        ChunkGc::collect(config.gc_grace_hours).await?;
        Changes::prune(config.changes_retention_days).await?;
        Ok(())
    }
}

/// Hang tuan: tinh lai `ref_count`, xoa object chunk khong co hang `blobs`.
#[derive(Queueable)]
pub struct ChunkReconcileJob;

#[job]
impl ChunkReconcileJob {
    pub async fn handle(self) -> laravel::Result<()> {
        ChunkGc::reconcile(SyncConfig::current().gc_grace_hours).await?;
        Ok(())
    }
}

/// Hang ngay: chuyen chunk cu, lau khong doc sang disk `cold` (neu co).
#[derive(Queueable)]
pub struct ChunkTierJob;

#[job]
impl ChunkTierJob {
    pub async fn handle(self) -> laravel::Result<()> {
        ChunkTiering::run(SyncConfig::current().cold_after_days, TIER_BATCH).await?;
        Ok(())
    }
}
