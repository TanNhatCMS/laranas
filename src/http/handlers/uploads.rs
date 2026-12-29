//! Upload chia manh co the tiep tuc (Req 11.1-11.5, 15.1).
//!
//! Route (trong nhom `Authenticate::via::<JwtAuth>()`):
//! - `POST /upload/init`     `{folder_id, file_name, size, relative_path?}`
//! - `POST|PUT /upload/part?session_id=&index=`  body = byte tho cua manh
//! - `POST /upload/complete` `{session_id}`
//! - `POST /upload/status`   `{session_id}`
//!
//! Quyen: `create` tren folder dich (init, complete); them `update` khi ten
//! file da ton tai trong folder (ghi de, Req 11.9). Phien chi thuoc ve user
//! tao ra no (service tra `NotFound` -> 404 neu khong phai chu).
use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::UploadConfig;
use crate::http::handlers::common::{check_folder_permission, on_own_task};
use crate::http::{respond, serialize, validate};
use crate::jobs::{ContentIndexJob, ThumbnailJob};
use crate::models::{File, User};
use crate::services::activity_log::{ACTION_CREATED, ACTION_UPDATED, ActivityLogService};
use crate::services::changes::{ChangeAction, Changes};
use crate::services::file_disk;
use crate::services::file_versions::VersionError;
use crate::services::messages;
use crate::services::upload_paths::{ensure_subfolders, parse_relative_path};
use crate::services::upload_sessions::{Completed, UploadError, UploadSessionService};

/// Query string cua `POST|PUT /upload/part`.
#[laravel::query]
pub struct PartQuery {
    pub session_id: Option<u64>,
    pub index: Option<i64>,
}

fn unprocessable(message: impl Into<String>, data: Value) -> Response {
    Json(json!({ "success": false, "message": message.into(), "data": data })).with_status(422)
}

/// Anh xa `UploadError` sang response (Req 11.4, 8.3).
fn upload_error_response(err: UploadError) -> respond::ApiResult {
    match err {
        UploadError::NotFound => Ok(respond::not_found(messages::not_found("Phiên tải lên"))),
        UploadError::FolderNotFound => Ok(respond::not_found(messages::not_found("Thư mục"))),
        UploadError::Invalid(message) => Ok(unprocessable(message, Value::Null)),
        UploadError::NotActive(message) => Ok(respond::fail(409, message)),
        UploadError::QuotaExceeded(exceeded) => Ok(respond::quota_exceeded(exceeded.used_bytes, exceeded.quota_bytes)),
        UploadError::MissingParts(missing) => Ok(unprocessable(
            "Thiếu một số mảnh của tập tin.",
            json!({ "missing_parts": missing }),
        )),
        UploadError::SizeMismatch { declared, actual } => Ok(unprocessable(
            "Tổng kích thước các mảnh không khớp với kích thước khai báo.",
            json!({ "declared_size": declared, "actual_size": actual }),
        )),
        UploadError::ReplaceTooLarge => Ok(respond::fail(413, "Tập tin quá lớn để ghi đè tập tin đã có.")),
        UploadError::Version(VersionError::NotFound) => {
            Ok(respond::not_found(messages::not_found("Tập tin hoặc phiên bản")))
        }
        UploadError::Version(VersionError::NoContent) => Ok(respond::bad_request(messages::unique("Name"))),
        UploadError::Version(VersionError::QuotaExceeded(exceeded)) => {
            Ok(respond::quota_exceeded(exceeded.used_bytes, exceeded.quota_bytes))
        }
        UploadError::Version(VersionError::HashMismatch) => Ok(respond::fail(
            409,
            "Nội dung phiên bản không còn khớp với mã băm đã lưu.",
        )),
        UploadError::Version(VersionError::Storage(err)) | UploadError::Storage(err) => file_disk::reject(err),
        UploadError::Version(VersionError::Db(err)) | UploadError::Db(err) => Err(err),
    }
}

/// `create` tren folder; them `update` neu ten da co trong folder (ghi de).
async fn check_upload_permission(user: &User, folder_id: u64, file_name: &str) -> laravel::Result<Option<Response>> {
    if let Some(err) = check_folder_permission(user, folder_id, "create", false).await? {
        return Ok(Some(err));
    }
    let exists = File::query()
        .filter(File::deleted_at.is_null() & File::name.eq(file_name) & File::folder_id.eq(folder_id))
        .count()
        .await?
        > 0;
    if exists {
        return check_folder_permission(user, folder_id, "update", false).await;
    }
    Ok(None)
}

/// Thu muc dich va ten file cua mot upload (Req 11.8). `relative_path` (vd
/// `photos/2024/a.jpg`, tinh tu `folder_id`, gom ca ten file): tao thu muc con
/// thieu (can `create` tren `folder_id`), file vao thu muc cuoi; `given_name`
/// co the bo qua, neu co phai bang doan cuoi. Duong dan sai (`..`, tuyet doi,
/// doan rong) -> 422. Dung chung cho `upload/init` va `chunk-negotiations`.
pub(crate) async fn upload_target(
    user: &User,
    folder_id: u64,
    given_name: Option<&str>,
    relative_path: Option<&str>,
    name_field: &str,
) -> laravel::Result<Result<(u64, String), Response>> {
    let Some(path) = relative_path else {
        return Ok(match given_name {
            Some(name) => Ok((folder_id, name.to_string())),
            None => Err(respond::bad_request(messages::required(name_field))),
        });
    };
    let parsed = match parse_relative_path(path) {
        Ok(parsed) => parsed,
        Err(message) => return Ok(Err(unprocessable(message, Value::Null))),
    };
    if given_name.is_some_and(|name| name != parsed.file_name) {
        return Ok(Err(unprocessable(
            format!("{name_field} must equal the last segment of relative_path"),
            Value::Null,
        )));
    }
    if parsed.folders.is_empty() {
        return Ok(Ok((folder_id, parsed.file_name)));
    }
    if let Some(err) = check_folder_permission(user, folder_id, "create", false).await? {
        return Ok(Err(err));
    }
    match ensure_subfolders(user, folder_id, &parsed.folders).await {
        Ok(leaf) => Ok(Ok((leaf, parsed.file_name))),
        Err(err) => upload_error_response(err).map(Err),
    }
}

/// POST /api/v1/upload/init — `{folder_id, file_name, size, relative_path?}` (byte).
/// `relative_path`: xem `upload_target`. Ghi de ten co san co phien ban (11.9).
/// 200: `{success, data:{session_id, part_size, part_count}}`.
pub async fn init(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(folder_id) = validate::as_u64(&body, "folder_id") else {
        return Ok(respond::bad_request(messages::required("folder")));
    };
    let given_name = validate::as_str(&body, "file_name")
        .map(str::trim)
        .filter(|n| !n.is_empty());
    let relative_path = validate::as_str(&body, "relative_path").filter(|p| !p.is_empty());
    let Some(size) = validate::as_i64(&body, "size") else {
        return Ok(respond::bad_request(messages::required("size")));
    };

    let (folder_id, file_name) = match upload_target(&user, folder_id, given_name, relative_path, "file_name").await? {
        Ok(target) => target,
        Err(response) => return Ok(response),
    };
    let file_name = file_name.as_str();
    if let Some(err) = check_upload_permission(&user, folder_id, file_name).await? {
        return Ok(err);
    }
    match UploadSessionService::init(user.id, folder_id, file_name, size, None).await {
        Ok(session) => Ok(respond::ok(json!({
            "session_id": session.session_id,
            "part_size": session.part_size,
            "part_count": session.part_count,
        }))),
        Err(err) => upload_error_response(err),
    }
}

/// POST|PUT /api/v1/upload/part?session_id=&index= — body la byte tho cua
/// manh (`Content-Type: application/octet-stream`). Gui lai cung `index` thay
/// the manh cu (Req 11.2, 11.10). 200: `{success, data:{session_id, index, size}}`.
pub async fn part(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let query = request.query::<PartQuery>().await?;
    let (Some(session_id), Some(index)) = (query.session_id, query.index) else {
        return Ok(respond::bad_request(messages::required("session_id, index")));
    };
    let Some(content) = request.content().filter(|bytes| !bytes.is_empty()) else {
        return Ok(respond::bad_request(messages::required("Body")));
    };
    let size = content.len();
    match UploadSessionService::put_part(session_id, user.id, index, content.clone()).await {
        Ok(()) => Ok(respond::ok(
            json!({ "session_id": session_id, "index": index, "size": size }),
        )),
        Err(err) => upload_error_response(err),
    }
}

/// POST /api/v1/upload/status — `{session_id}`.
/// 200: `{success, data:{session_id, status, file_name, folder_id, declared_size,
/// part_size, part_count, received_parts:[..], missing_parts:[..]}}`.
pub async fn status(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(session_id) = validate::as_u64(&body, "session_id") else {
        return Ok(respond::bad_request(messages::required("session_id")));
    };
    match UploadSessionService::status(session_id, user.id).await {
        Ok(status) => {
            let missing = crate::services::upload_sessions::missing_indexes(&status.received_parts, status.part_count);
            Ok(respond::ok(json!({
                "session_id": status.session.id,
                "status": status.session.status,
                "file_name": status.session.file_name,
                "folder_id": status.session.folder_id,
                "declared_size": status.session.declared_size,
                "part_size": status.session.part_size,
                "part_count": status.part_count,
                "received_parts": status.received_parts,
                "missing_parts": missing,
            })))
        }
        Err(err) => upload_error_response(err),
    }
}

/// POST /api/v1/upload/complete — `{session_id}`.
/// 200: `{success, message, data:{file, replaced}}`. Thieu manh / lech kich
/// thuoc -> 422 va phien duoc giu nguyen (Req 11.4).
pub async fn complete(
    Authenticated(user): Authenticated<User>,
    upload_config: Section<UploadConfig>,
    request: Request,
) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(session_id) = validate::as_u64(&body, "session_id") else {
        return Ok(respond::bad_request(messages::required("session_id")));
    };
    let session = match UploadSessionService::status(session_id, user.id).await {
        Ok(status) => status.session,
        Err(err) => return upload_error_response(err),
    };
    if let Some(err) = check_upload_permission(&user, session.folder_id, &session.file_name).await? {
        return Ok(err);
    }
    let user_id = user.id;
    let max_file_versions = upload_config.max_file_versions;
    let completed = match on_own_task(move || async move {
        UploadSessionService::complete(session_id, user_id, max_file_versions).await
    })
    .await?
    {
        Ok(completed) => completed,
        Err(err) => return upload_error_response(err),
    };
    let replaced = matches!(completed, Completed::Replaced(_));
    let mut file = completed.file().clone();
    let action = if replaced { ACTION_UPDATED } else { ACTION_CREATED };
    ActivityLogService::record_file(&user, action, file.id, None).await;
    let change = if replaced {
        file.version = Changes::claim_file(file.id, None).await?.unwrap_or(file.version);
        ChangeAction::Updated
    } else {
        ChangeAction::Created
    };
    Changes::record_file(Some(user.id), change, file.id, file.folder_id, None).await?;
    if file.file_type == "image" {
        ThumbnailJob::queue_for(file.id).await;
    }
    ContentIndexJob::queue_for(file.id).await;
    let perms = file.file_permissions(&user).await?;
    let upload_by = file.upload_by_name().await?;
    Ok(respond::ok_msg(
        "Tải lên thành công!",
        json!({ "file": serialize::file_json(&file, &perms, &upload_by), "replaced": replaced }),
    ))
}
