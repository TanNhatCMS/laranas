use laravel::model::model;
use laravel::time::Timestamp;

/// One run that registers the files already on a Storage_Disk and gives them to a user
/// (`services::disk_index`). `status` = "queued" | "running" | "cancelled" | "completed" | "failed".
#[model(table = "disk_indexes")]
pub struct DiskIndex {
    pub id: u64,
    pub disk_id: u64,
    /// Indexed directory, relative to the disk root; empty = the whole disk.
    pub path: String,
    /// Folder under Home that mirrors `path`.
    pub folder_id: Option<u64>,
    pub user_id: u64,
    /// Also hand files indexed earlier into `folder_id` over to `user_id`.
    pub reassign: bool,
    pub status: String,
    pub total_files: i64,
    pub indexed_files: i64,
    pub known_files: i64,
    pub reassigned_files: i64,
    pub failed_files: i64,
    pub error: Option<String>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
