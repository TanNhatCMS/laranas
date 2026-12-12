use laravel::auth::Authenticated;
use serde_json::json;

use crate::http::respond;
use crate::models::User;
use crate::services::changes::Changes;

/// POST /api/v1/changes/cursor — cursor hien tai: client lay day du trang
/// thai roi chi doc `POST /api/v1/changes` tu cursor nay.
pub async fn show(Authenticated(_user): Authenticated<User>) -> respond::ApiResult {
    Ok(respond::ok(json!({ "cursor": Changes::latest_cursor().await? })))
}
