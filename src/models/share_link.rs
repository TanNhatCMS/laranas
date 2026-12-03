use laravel::model::model;
use laravel::time::Timestamp;

/// Mot Share_Link (Req 6). Chi luu SHA-256 hex cua token (`token_hash`).
/// `revoked_at` NULL = con hieu luc. `shareable_type` = "file" | "folder".
#[model(table = "share_links")]
pub struct ShareLink {
    pub id: i64,
    pub token_hash: String,
    pub shareable_type: String,
    pub shareable_id: i64,
    pub role: String,
    pub expires_at: Option<Timestamp>,
    pub block_download: bool,
    pub created_by: i64,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
