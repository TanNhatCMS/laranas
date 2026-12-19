//! Thu muc goc tren mot o dia va thanh vien cua thu muc (trang Quan ly o dia).
use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::disk_folders::{self, DiskFolderError};
use crate::services::messages;

fn folder_error(err: DiskFolderError) -> respond::ApiResult {
    Ok(match err {
        DiskFolderError::DiskNotFound | DiskFolderError::FolderNotOnDisk | DiskFolderError::UserNotFound => {
            respond::not_found(err.to_string())
        }
        DiskFolderError::NameTaken | DiskFolderError::DiskUnavailable => respond::fail(409, err.to_string()),
        DiskFolderError::InvalidName | DiskFolderError::InvalidRole => respond::bad_request(err.to_string()),
        DiskFolderError::Db(err) => return Err(err),
    })
}

/// POST /api/v1/admin/disks/folders — `{disk_id}`: thu muc goc tren o dia kem thanh vien.
pub async fn index(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(disk_id) = validate::as_u64(&body, "disk_id") else {
        return Ok(respond::bad_request(messages::required("disk_id")));
    };
    match disk_folders::list(disk_id).await {
        Ok(folders) => Ok(respond::ok(json!({ "folders": folders }))),
        Err(err) => folder_error(err),
    }
}

/// POST /api/v1/admin/disks/folders/create — `{disk_id, name}`. Nguoi tao tro thanh admin cua thu muc.
pub async fn store(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(disk_id) = validate::as_u64(&body, "disk_id") else {
        return Ok(respond::bad_request(messages::required("disk_id")));
    };
    let Some(name) = validate::as_str(&body, "name") else {
        return Ok(respond::bad_request(messages::required("tên")));
    };
    match disk_folders::create(disk_id, name, &admin).await {
        Ok(folder) => Ok(Json(json!({
            "success": true,
            "message": "Đã tạo thư mục trên ổ đĩa.",
            "data": { "folder": { "id": folder.id, "name": folder.name, "disk_id": disk_id } },
        }))
        .with_status(201)),
        Err(err) => folder_error(err),
    }
}

/// POST /api/v1/admin/disks/folders/members — `{disk_id, folder_id, user_id, role}`;
/// `role` la admin|editor|viewer, hoac null de go user khoi thu muc.
pub async fn update(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let (Some(disk_id), Some(folder_id), Some(user_id)) = (
        validate::as_u64(&body, "disk_id"),
        validate::as_u64(&body, "folder_id"),
        validate::as_u64(&body, "user_id"),
    ) else {
        return Ok(respond::bad_request(messages::required("disk_id, folder_id, user_id")));
    };
    let role = match body.get("role") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(role)) => Some(role.as_str()),
        Some(_) => return Ok(respond::bad_request("Trường role phải là chuỗi hoặc null.")),
    };
    match disk_folders::set_member(disk_id, folder_id, user_id, role).await {
        Ok(()) => Ok(respond::ok(
            json!({ "folder_id": folder_id, "user_id": user_id, "role": role }),
        )),
        Err(err) => folder_error(err),
    }
}
