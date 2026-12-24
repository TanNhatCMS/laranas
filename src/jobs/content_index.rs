use laravel::queue::{Queueable, job};

use crate::services::search::ContentIndex;

/// Chi muc noi dung txt/md/csv/pdf/docx/xlsx/pptx sau upload/ghi de (Req 13.3). Trich that bai
/// chi ghi log va khong thu lai; dispatch loi khong lam hong upload.
#[derive(Queueable)]
pub struct ContentIndexJob {
    pub file_id: u64,
}

#[job(tries = 2, backoff = [30.seconds()])]
impl ContentIndexJob {
    pub async fn handle(self) -> laravel::Result<()> {
        ContentIndex::index_file(self.file_id).await.map(|_| ())
    }

    async fn failed(self, error: &laravel::Error) {
        tracing::error!(file_id = self.file_id, error = %error, "content indexing failed for file {}", self.file_id);
    }
}

impl ContentIndexJob {
    /// Xep job neu chi muc bat; loi dispatch chi duoc ghi log.
    pub async fn queue_for(file_id: u64) {
        if !crate::services::search::content_index_enabled() {
            return;
        }
        // Boxed: with the sync queue the whole job runs inside this future.
        if let Err(err) = Box::pin(async { Self::dispatch(Self { file_id }).await }).await {
            tracing::error!(file_id, error = %err, "cannot queue content index job for file {file_id}");
        }
    }
}
