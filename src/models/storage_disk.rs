use laravel::model::model;
use laravel::time::Timestamp;

/// Mot Storage_Disk (Req 1.1). `config` la JSON theo driver; secret khong
/// bao gio duoc tra ra API/log. `driver` = "local" | "s3";
/// `health_status` = "online" | "degraded" | "offline".
#[model(table = "storage_disks")]
pub struct StorageDisk {
    pub id: u64,
    pub name: String,
    pub driver: String,
    pub config: serde_json::Value,
    pub is_default: bool,
    pub is_enabled: bool,
    pub read_only: bool,
    pub health_status: String,
    pub health_message: Option<String>,
    pub health_checked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
