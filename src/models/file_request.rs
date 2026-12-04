use laravel::model::model;
use laravel::time::Timestamp;

/// File request (Req 14.4): link tai len cong khai vao dung mot folder.
/// Chi luu SHA-256 hex cua token (`token_hash`), giong `share_links`.
#[model(table = "file_requests")]
pub struct FileRequest {
    pub id: u64,
    pub folder_id: u64,
    pub token_hash: String,
    pub created_by: u64,
    pub expires_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
}
