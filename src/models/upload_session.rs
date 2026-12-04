use laravel::model::model;
use laravel::time::Timestamp;

/// Phien upload chia manh (Req 11). `status`: `in_progress` | `completed` |
/// `expired`. `last_activity_at` la moc de quet het han 24 gio.
#[model(table = "upload_sessions")]
pub struct UploadSession {
    pub id: i64,
    pub user_id: i64,
    pub folder_id: i64,
    pub file_name: String,
    pub declared_size: i64,
    pub part_size: i64,
    pub status: String,
    pub last_activity_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
