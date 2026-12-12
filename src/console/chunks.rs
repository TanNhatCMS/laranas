use laravel::console::{Console, command};

use crate::config::SyncConfig;
use crate::jobs::TIER_BATCH;
use crate::services::chunk_gc::ChunkGc;
use crate::services::chunk_tier::ChunkTiering;
use crate::services::file_versions::FileVersionService;

/// Chuyen cac phien ban file kieu cu (`versions/{file_id}/{n}`) sang chunk
/// store. Chay lai an toan: chi dong chua chuyen moi duoc xu ly.
/// Chay: `cargo run -- laranas:chunks:backfill`.
#[command("laranas:chunks:backfill")]
async fn backfill(console: &mut Console) {
    // Tren Tokio worker (stack 2 MB) nhu `laranas:thumbnails:regenerate`.
    let result = laravel::task::spawn(async { FileVersionService::backfill_chunks(100).await })
        .await
        .unwrap_or_else(|err| Err(laravel::Error::msg(format!("backfill task failed: {err}"))));
    match result {
        Ok(report) => console.info(format!(
            "Da chuyen {} phien ban sang chunk, {} loi (giu nguyen, xem log).",
            report.converted, report.failed
        )),
        Err(err) => console.error(format!("Backfill dung giua chung: {err}")),
    }
}

/// Chay ngay mot lan GC chunk (nhu `ChunkGcJob`, khong prune `changes`).
/// Chay: `cargo run -- laranas:chunks:gc`.
#[command("laranas:chunks:gc")]
async fn gc(console: &mut Console) {
    let grace = SyncConfig::current().gc_grace_hours;
    match ChunkGc::collect(grace).await {
        Ok(report) => console.info(format!(
            "Da xoa {} chunk mo coi, {} negotiation het han.",
            report.deleted_blobs, report.expired_negotiations
        )),
        Err(err) => console.error(format!("GC chunk loi: {err}")),
    }
}

/// Tinh lai `ref_count` va xoa object chunk khong co hang `blobs`.
/// Chay: `cargo run -- laranas:chunks:reconcile`.
#[command("laranas:chunks:reconcile")]
async fn reconcile(console: &mut Console) {
    let grace = SyncConfig::current().gc_grace_hours;
    match ChunkGc::reconcile(grace).await {
        Ok(report) => console.info(format!(
            "Da sua {} ref_count, xoa {} object mo coi.",
            report.fixed_counts, report.orphan_objects
        )),
        Err(err) => console.error(format!("Doi soat chunk loi: {err}")),
    }
}

/// Chuyen chunk cu, lau khong doc sang disk `cold`.
/// Chay: `cargo run -- laranas:chunks:tier`.
#[command("laranas:chunks:tier")]
async fn tier(console: &mut Console) {
    let days = SyncConfig::current().cold_after_days;
    match ChunkTiering::run(days, TIER_BATCH).await {
        Ok(report) => console.info(format!(
            "Da chuyen {} chunk sang disk lanh, {} loi (xem log).",
            report.moved, report.failed
        )),
        Err(err) => console.error(format!("Phan tang chunk loi: {err}")),
    }
}
