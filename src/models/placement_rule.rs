use laravel::model::model;
use laravel::time::Timestamp;

/// Quy tac dat file moi vao disk theo folder hoac Shared_Drive (Req 4.11).
/// Dung mot trong hai `folder_id` / `shared_drive_id`.
#[model(table = "placement_rules")]
pub struct PlacementRule {
    pub id: u64,
    pub folder_id: Option<u64>,
    pub shared_drive_id: Option<u64>,
    pub disk_id: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
