use laravel::queue::{Queueable, job};

use crate::services::trash_purge::SystemClock;
use crate::services::upload_sessions::UploadSessionService;

/// Het han phien upload chia manh khong hoat dong 24 gio va xoa manh tam
/// (Req 11.6). Chay moi gio (xem `console::schedule`).
#[derive(Queueable)]
pub struct UploadSessionExpiryJob;

#[job]
impl UploadSessionExpiryJob {
    pub async fn handle(self) -> laravel::Result<()> {
        UploadSessionService::expire_inactive(&SystemClock).await?;
        Ok(())
    }
}
