use laravel::queue::{Queueable, job};

use crate::services::disk_migration::DiskMigrationService;

/// Di chuyen file giua hai Storage_Disk (Req 5.1). Chay lai an toan: file da
/// o disk dich bi bo qua (Req 5.6).
#[derive(Queueable)]
pub struct DiskMigrationJob {
    pub migration_id: u64,
}

#[job]
impl DiskMigrationJob {
    pub async fn handle(self) -> laravel::Result<()> {
        DiskMigrationService::run(self.migration_id).await
    }
}
