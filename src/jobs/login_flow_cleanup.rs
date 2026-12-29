use laravel::queue::{Queueable, job};

use crate::config::NextcloudConfig;
use crate::services::nextcloud::login_flow::LoginFlowService;

/// Xóa các luồng Login Flow v2 đã quá thời gian sống (docs/spec-nextcloud-compat.md
/// §3.2): đang chờ mà không ai duyệt, đã duyệt nhưng client không lấy app password.
/// Chạy hằng ngày (xem `console::schedule`).
#[derive(Queueable)]
pub struct LoginFlowCleanupJob;

#[job]
impl LoginFlowCleanupJob {
    pub async fn handle(self) -> laravel::Result<()> {
        let ttl_minutes = NextcloudConfig::current().login_flow_ttl_minutes;
        LoginFlowService::purge_expired(ttl_minutes).await?;
        Ok(())
    }
}
