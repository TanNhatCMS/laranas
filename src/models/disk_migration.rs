use laravel::model::model;
use laravel::time::Timestamp;

/// Tien trinh di chuyen du lieu giua hai Storage_Disk (Req 5.2).
/// `status` = "queued" | "running" | "cancelled" | "completed" | "failed".
#[model(table = "disk_migrations")]
pub struct DiskMigration {
    pub id: u64,
    pub source_disk_id: u64,
    pub target_disk_id: u64,
    pub status: String,
    pub total_files: i64,
    pub moved_files: i64,
    pub failed_files: i64,
    pub bytes_moved: i64,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
