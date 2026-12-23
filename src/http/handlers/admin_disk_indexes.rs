//! Index the files already on a disk and give them to a user (disk management page).
use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::common::on_own_task;
use crate::http::{respond, validate};
use crate::models::{DiskIndex, Folder, User};
use crate::services::disk_folders::DiskFolderError;
use crate::services::disk_index::{self, DiskIndexError, StartInput};
use crate::services::messages;

fn index_error(err: DiskIndexError) -> respond::ApiResult {
    let message = err.to_string();
    Ok(match err {
        DiskIndexError::DiskNotFound | DiskIndexError::UserNotFound | DiskIndexError::NotFound => {
            respond::not_found(message)
        }
        DiskIndexError::InvalidPath | DiskIndexError::Empty => respond::bad_request(message),
        DiskIndexError::DiskDisabled
        | DiskIndexError::AlreadyActive
        | DiskIndexError::NotActive
        | DiskIndexError::Covered(_)
        | DiskIndexError::Trashed(_)
        | DiskIndexError::Folder(DiskFolderError::NameTaken) => respond::fail(409, message),
        DiskIndexError::Folder(_) => respond::bad_request(message),
        DiskIndexError::Unreadable(_) => respond::fail(503, message),
        DiskIndexError::Storage(err) => respond::fail(err.status(), message),
        DiskIndexError::Db(err) => return Err(err),
    })
}

async fn index_json(index: &DiskIndex) -> laravel::Result<Value> {
    let folder = match index.folder_id {
        Some(id) => Folder::find_alive(id).await?,
        None => None,
    };
    let user = User::find(index.user_id).await?;
    Ok(json!({
        "id": index.id,
        "disk_id": index.disk_id,
        "path": index.path,
        "folder": folder.map(|folder| json!({ "id": folder.id, "name": folder.name })),
        "user": user.map(|user| json!({ "id": user.id, "name": user.name, "username": user.username })),
        "reassign": index.reassign,
        "status": index.status,
        "total_files": index.total_files,
        "indexed_files": index.indexed_files,
        "known_files": index.known_files,
        "reassigned_files": index.reassigned_files,
        "failed_files": index.failed_files,
        "error": index.error,
        "started_at": index.started_at,
        "finished_at": index.finished_at,
        "created_at": index.created_at,
    }))
}

/// POST /api/v1/admin/disks/browse — `{disk_id, path?}`: directories directly in `path` on the disk.
pub async fn browse(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(disk_id) = validate::as_u64(&body, "disk_id") else {
        return Ok(respond::bad_request(messages::required("disk_id")));
    };
    match disk_index::browse(disk_id, validate::as_str(&body, "path").unwrap_or_default()).await {
        Ok(found) => Ok(respond::ok(json!({
            "path": found.path,
            "directories": found.directories,
            "files": found.files,
        }))),
        Err(err) => index_error(err),
    }
}

/// POST /api/v1/admin/disks/indexes — `{disk_id}`: latest runs of the disk.
pub async fn index(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(disk_id) = validate::as_u64(&body, "disk_id") else {
        return Ok(respond::bad_request(messages::required("disk_id")));
    };
    let mut indexes = Vec::new();
    for run in disk_index::runs(disk_id).await? {
        indexes.push(index_json(&run).await?);
    }
    Ok(respond::ok(json!({ "indexes": indexes })))
}

/// POST /api/v1/admin/disks/indexes/create — `{disk_id, path?, user_id, role?, name?, reassign?}`.
pub async fn store(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let (Some(disk_id), Some(user_id)) = (validate::as_u64(&body, "disk_id"), validate::as_u64(&body, "user_id"))
    else {
        return Ok(respond::bad_request(messages::required("disk_id, user_id")));
    };
    // Own task: creating the folder and its roles nests three transactions, too deep for what the
    // middleware leaves of the request's stack in a debug build.
    let started = on_own_task(move || async move {
        let input = StartInput {
            disk_id,
            path: validate::as_str(&body, "path").unwrap_or_default(),
            user_id,
            role: validate::as_str(&body, "role").unwrap_or("admin"),
            name: validate::as_str(&body, "name"),
            reassign: validate::as_bool(&body, "reassign").unwrap_or(false),
        };
        disk_index::start(input, &admin).await
    })
    .await?;
    match started {
        Ok(run) => Ok(Json(json!({
            "success": true,
            "message": "Đã bắt đầu index dữ liệu trên ổ đĩa.",
            "data": { "index": index_json(&run).await? },
        }))
        .with_status(201)),
        Err(err) => index_error(err),
    }
}

/// POST /api/v1/admin/disks/indexes/cancel — `{index_id}`.
pub async fn destroy(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(index_id) = validate::as_u64(&body, "index_id") else {
        return Ok(respond::bad_request(messages::required("index_id")));
    };
    match disk_index::cancel(index_id).await {
        Ok(run) => Ok(respond::ok(json!({ "index": index_json(&run).await? }))),
        Err(err) => index_error(err),
    }
}
