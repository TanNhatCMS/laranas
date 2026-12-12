use laravel::queue::{Queueable, job};

use crate::services::disk_health::DiskHealthService;

/// Kiem tra suc khoe moi Storage_Disk dang bat (Req 3.1). Chay moi 5 phut
/// (xem `console::schedule`).
#[derive(Queueable)]
pub struct DiskHealthCheckJob;

#[job]
impl DiskHealthCheckJob {
    pub async fn handle(self) -> laravel::Result<()> {
        DiskHealthService::check_all_enabled().await
    }
}
