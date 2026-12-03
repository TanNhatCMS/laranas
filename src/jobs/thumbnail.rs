use laravel::queue::{Queueable, job};

use crate::services::thumbnails::ThumbnailService;

/// Sinh thumbnail toi da 320x320 cho file anh vua upload (Req 10.1, 10.3).
/// Dispatch tu `files::store`; loi dispatch/xu ly khong lam hong upload. Job
/// thu lai toi da 3 lan; khi het luot, `failed` ghi loi (job nam trong
/// `failed_jobs`) va file hien placeholder (Req 10.3, 10.7).
#[derive(Queueable)]
pub struct ThumbnailJob {
    pub file_id: i64,
}

#[job(tries = 3, backoff = [10.seconds(), 1.minutes()])]
impl ThumbnailJob {
    pub async fn handle(self) -> laravel::Result<()> {
        ThumbnailService::generate(self.file_id).await
    }

    async fn failed(self, error: &laravel::Error) {
        tracing::error!(file_id = self.file_id, error = %error, "thumbnail generation failed for file {}", self.file_id);
    }
}

impl ThumbnailJob {
    /// Xep job vao queue ma khong bao gio lam hong request goi (Req 10.3):
    /// loi dispatch chi duoc ghi log.
    pub async fn queue_for(file_id: i64) {
        if let Err(err) = Self::dispatch(Self { file_id }).await {
            tracing::error!(file_id, error = %err, "cannot queue thumbnail job for file {file_id}");
        }
    }
}
