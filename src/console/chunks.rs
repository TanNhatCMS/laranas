use laravel::console::{Console, command};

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
