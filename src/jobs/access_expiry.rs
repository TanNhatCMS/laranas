use laravel::queue::{Queueable, job};

use crate::services::{access_denials, access_expirations, access_grants};

/// Gỡ hẳn quyền đã hết hạn, cả quyền hệ thống lẫn quyền trên thư mục và tệp, và dọn số liệu 403 cũ.
/// Quyền hết hạn đã mất hiệu lực từ trước đó; job này chỉ dọn và ghi nhật ký.
#[derive(Queueable)]
pub struct AccessExpiryJob;

#[job]
impl AccessExpiryJob {
    pub async fn handle(self) -> laravel::Result<()> {
        run_access_expiry().await.map(drop)
    }
}

/// Trả (số người bị gỡ quyền hệ thống, số lượt chia sẻ bị gỡ).
pub async fn run_access_expiry() -> laravel::Result<(usize, u64)> {
    let users = access_expirations::expire_due().await?;
    let grants = access_grants::prune_expired().await?;
    access_denials::prune().await?;
    Ok((users, grants))
}
