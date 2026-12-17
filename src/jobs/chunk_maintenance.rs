//! Bao tri chunk store va nhat ky `changes` (docs/ke-hoach-delta-sync.md, P6).
//! Lich chay o `console::schedule`; cau hinh o `SyncConfig`.
use laravel::queue::{Queueable, job};
use serde_json::json;

use crate::config::SyncConfig;
use crate::services::changes::Changes;
use crate::services::chunk_gc::{ChunkGc, GcReport, ReconcileReport};
use crate::services::chunk_tier::{ChunkTiering, TierReport};
use crate::services::maintenance_runs::{CHUNKS_GC, CHUNKS_RECONCILE, CHUNKS_TIER, MaintenanceRuns};

pub async fn run_gc(grace_hours: i64) -> laravel::Result<GcReport> {
    MaintenanceRuns::track(
        CHUNKS_GC,
        ChunkGc::collect(grace_hours),
        |r| json!({ "deleted_blobs": r.deleted_blobs, "expired_negotiations": r.expired_negotiations }),
    )
    .await
}

pub async fn run_reconcile(grace_hours: i64) -> laravel::Result<ReconcileReport> {
    MaintenanceRuns::track(
        CHUNKS_RECONCILE,
        ChunkGc::reconcile(grace_hours),
        |r| json!({ "fixed_counts": r.fixed_counts, "orphan_objects": r.orphan_objects }),
    )
    .await
}

pub async fn run_tier(cold_after_days: i64) -> laravel::Result<TierReport> {
    MaintenanceRuns::track(
        CHUNKS_TIER,
        ChunkTiering::run(cold_after_days, TIER_BATCH),
        |r| json!({ "moved": r.moved, "failed": r.failed }),
    )
    .await
}

/// So blob toi da chuyen sang disk `cold` moi lan chay.
pub const TIER_BATCH: i64 = 1000;

/// Hang ngay: xoa negotiation het han, blob mo coi qua an han, `changes` cu.
#[derive(Queueable)]
pub struct ChunkGcJob;

#[job]
impl ChunkGcJob {
    pub async fn handle(self) -> laravel::Result<()> {
        let config = SyncConfig::current();
        run_gc(config.gc_grace_hours).await?;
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
        run_reconcile(SyncConfig::current().gc_grace_hours).await?;
        Ok(())
    }
}

/// Hang ngay: chuyen chunk cu, lau khong doc sang disk `cold` (neu co).
#[derive(Queueable)]
pub struct ChunkTierJob;

#[job]
impl ChunkTierJob {
    pub async fn handle(self) -> laravel::Result<()> {
        run_tier(SyncConfig::current().cold_after_days).await?;
        Ok(())
    }
}
