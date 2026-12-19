use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::common::{check_folder_permission, required_id};
use crate::http::handlers::file_commits::{on_own_task, sync_error_response};
use crate::http::{respond, validate};
use crate::models::{File, User};
use crate::services::messages;
use crate::services::sync_commits::SyncCommits;

/// POST /api/v1/files/manifest — `{id, version?}`. Danh sach chunk cua noi
/// dung hien tai (hoac cua phien ban `version`), de client chi tai chunk
/// minh chua co (`POST /api/v1/chunks/show`). Quyen `read`.
pub async fn show(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = required_id(&body) else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(file) = File::find_alive(id).await? else {
        return Ok(respond::not_found("Không tìm thấy tập tin"));
    };
    if let Some(err) = check_folder_permission(&user, file.folder_id, "read", false).await? {
        return Ok(err);
    }
    let version = validate::as_i64(&body, "version");
    match on_own_task(move || async move { SyncCommits::manifest(&file, version).await }).await? {
        Ok(manifest) => Ok(respond::ok(json!({ "manifest": manifest }))),
        Err(err) => sync_error_response(err),
    }
}
