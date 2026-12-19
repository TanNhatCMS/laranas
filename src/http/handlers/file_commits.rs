//! Delta upload, buoc cuoi (docs/ke-hoach-delta-sync.md, P4).
use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::prelude::*;
use serde_json::{Value, json};
use std::future::Future;

use crate::config::UploadConfig;
use crate::http::handlers::common::check_folder_permission;
use crate::http::{respond, serialize, validate};
use crate::jobs::{ContentIndexJob, ThumbnailJob};
use crate::models::User;
use crate::services::chunk_store::ChunkError;
use crate::services::file_disk;
use crate::services::file_versions::VersionError;
use crate::services::messages;
use crate::services::sync_commits::{Committed, SyncCommits, SyncError};

fn fail_with(status: u16, message: &str, data: Value) -> Response {
    Json(json!({ "success": false, "message": message, "data": data })).with_status(status)
}

/// Chạy `work` trên một task riêng (dùng chung cho các handler P4): lồng trong request,
/// future của nó làm tràn stack 2 MiB của test thread. `work` là closure để future lớn
/// chỉ được tạo bên trong task, không phải trên stack của handler.
pub(crate) async fn on_own_task<T, F, Fut>(work: F) -> laravel::Result<Result<T, SyncError>>
where
    T: Send + 'static,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = Result<T, SyncError>> + Send + 'static,
{
    laravel::task::spawn(async move { work().await })
        .await
        .map_err(|err| laravel::Error::msg(format!("đồng bộ chạy trên task bị panic: {err}")))
}

/// Anh xa loi delta upload sang envelope (dung chung cho cac handler P4).
pub(crate) fn sync_error_response(err: SyncError) -> respond::ApiResult {
    match err {
        SyncError::Invalid(message) => Ok(respond::bad_request(message)),
        SyncError::NotFound => Ok(respond::not_found(messages::not_found("Tập tin hoặc chunk"))),
        SyncError::NameTaken => Ok(respond::bad_request(messages::unique("Name"))),
        SyncError::TooLarge => Ok(respond::fail(413, "Tập tin quá lớn cho tải lên delta.")),
        SyncError::QuotaExceeded(exceeded) => Ok(respond::quota_exceeded(exceeded.used_bytes, exceeded.quota_bytes)),
        SyncError::MissingChunks(missing) => Ok(fail_with(
            400,
            "Còn chunk chưa được gửi.",
            json!({ "missing": missing }),
        )),
        SyncError::Conflict(current) => Ok(respond::version_conflict(current)),
        SyncError::Chunk(ChunkError::Empty | ChunkError::TooLarge { .. } | ChunkError::InvalidHash) => {
            Ok(respond::bad_request("Chunk không hợp lệ."))
        }
        SyncError::Chunk(ChunkError::NotFound(_) | ChunkError::HashMismatch(_))
        | SyncError::Version(VersionError::HashMismatch) => {
            Ok(respond::fail(409, "Một chunk đã lưu bị mất hoặc hỏng."))
        }
        SyncError::Version(VersionError::QuotaExceeded(exceeded)) => {
            Ok(respond::quota_exceeded(exceeded.used_bytes, exceeded.quota_bytes))
        }
        SyncError::Version(VersionError::NotFound) => Ok(respond::not_found(messages::not_found("Tập tin"))),
        SyncError::Version(VersionError::NoContent) => Ok(respond::bad_request(messages::unique("Name"))),
        SyncError::Storage(err)
        | SyncError::Chunk(ChunkError::Storage(err))
        | SyncError::Version(VersionError::Storage(err)) => file_disk::reject(err),
        SyncError::Db(err) | SyncError::Chunk(ChunkError::Db(err)) | SyncError::Version(VersionError::Db(err)) => {
            Err(err)
        }
    }
}

/// POST /api/v1/file-commits — `{negotiation_id, on_conflict?: "reject"|"copy"}`.
/// Ghep cac chunk cua negotiation thanh noi dung: file moi (`created`), ghi
/// de file co san (`updated`) hoac ban xung dot (`conflict_copy`) khi
/// `base_version` lech va `on_conflict = copy`. Lech ma `reject` -> 409.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    upload_config: Section<UploadConfig>,
    request: Request,
) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "negotiation_id") else {
        return Ok(respond::bad_request(messages::required("negotiation_id")));
    };
    let copy = match validate::as_str(&body, "on_conflict").unwrap_or("reject") {
        "reject" => false,
        "copy" => true,
        _ => return Ok(respond::bad_request(messages::regex("on_conflict"))),
    };
    let Some(negotiation) = SyncCommits::find(id, user.id).await? else {
        return Ok(respond::not_found(messages::not_found("Negotiation")));
    };
    let permission = if negotiation.file_id.is_some() {
        "update"
    } else {
        "create"
    };
    if let Some(err) = check_folder_permission(&user, negotiation.folder_id, permission, false).await? {
        return Ok(err);
    }
    let max_file_versions = upload_config.max_file_versions;
    let task_user = user.clone();
    let committed = match on_own_task(move || async move {
        SyncCommits::commit(&task_user, &negotiation, copy, max_file_versions).await
    })
    .await?
    {
        Ok(committed) => committed,
        Err(err) => return sync_error_response(err),
    };
    let outcome = match committed {
        Committed::Created(_) => "created",
        Committed::Updated(_) => "updated",
        Committed::ConflictCopy(_) => "conflict_copy",
    };
    let file = committed.file();
    if file.file_type == "image" {
        ThumbnailJob::queue_for(file.id).await;
    }
    ContentIndexJob::queue_for(file.id).await;
    let perms = file.file_permissions(&user).await?;
    let upload_by = file.upload_by_name().await?;
    Ok(respond::ok_msg(
        "Tải lên thành công!",
        json!({ "file": serialize::file_json(file, &perms, &upload_by), "outcome": outcome }),
    ))
}
