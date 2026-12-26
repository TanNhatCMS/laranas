use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::common::on_own_task;
use crate::http::{respond, serialize, validate};
use crate::models::User;
use crate::services::activity_log::{
    ACTION_DRIVE_MEMBER_ADDED, ACTION_DRIVE_MEMBER_REMOVED, ACTION_DRIVE_MEMBER_ROLE_CHANGED, ActivityLogService,
};
use crate::services::messages;
use crate::services::shared_drives::{DriveError, SharedDrive, SharedDriveService};

/// Anh xa loi service -> HTTP (400 du lieu sai, 404 khong thay, 409 trung).
pub(crate) fn error_response(err: DriveError) -> respond::ApiResult {
    Ok(match err {
        DriveError::DriveNotFound => respond::not_found(messages::not_found("Shared drive")),
        DriveError::UserNotFound => respond::not_found(messages::not_found("Người dùng")),
        DriveError::NotMember => respond::not_found("Người dùng không phải thành viên của drive."),
        DriveError::InvalidName => respond::bad_request(messages::required("tên")),
        DriveError::InvalidRole => respond::bad_request(messages::in_list("role")),
        DriveError::NameTaken => respond::bad_request(messages::unique("Tên")),
        DriveError::LimitReached(max) => respond::forbidden(messages::drive_limit_reached(max)),
        DriveError::AlreadyMember => respond::fail(409, "Người dùng đã là thành viên của drive."),
        DriveError::NoCustodian => respond::bad_request(messages::cannot_delete("Người dùng")),
        DriveError::Db(err) => return Err(err),
    })
}

pub(crate) async fn drive_json(drive: &SharedDrive) -> laravel::Result<Value> {
    let usage = crate::services::quota::QuotaService::drive_usage(drive.id).await?;
    let mut value = drive.to_json();
    value["used_bytes"] = json!(usage.used_bytes);
    value["quota_bytes"] = json!(usage.quota_bytes);
    value["file_count"] = json!(usage.file_count);
    Ok(value)
}

/// POST /api/v1/admin/shared-drives/create — `{name}`. Tao drive + folder goc
/// thuoc drive; nguoi tao la admin cua folder goc.
pub async fn create(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(name) = validate::as_str(&body, "name") else {
        return Ok(respond::bad_request(messages::required("tên")));
    };
    match SharedDriveService::create(name, &admin).await {
        Ok(drive) => Ok(respond::ok_msg(
            "Shared drive created.",
            json!({ "shared_drive": drive_json(&drive).await? }),
        )),
        Err(err) => error_response(err),
    }
}

/// POST /api/v1/admin/shared-drives/list — moi drive kem used/quota.
pub async fn list(_request: Request) -> respond::ApiResult {
    let mut out = Vec::new();
    for drive in SharedDriveService::list().await? {
        out.push(drive_json(&drive).await?);
    }
    Ok(respond::ok(json!({ "shared_drives": out })))
}

/// POST /api/v1/admin/shared-drives/members — `{drive_id}`.
pub async fn members(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(drive_id) = validate::as_u64(&body, "drive_id") else {
        return Ok(respond::bad_request(messages::required("drive_id")));
    };
    match SharedDriveService::members(drive_id).await {
        Ok(members) => Ok(respond::ok(serialize::members_json(&members))),
        Err(err) => error_response(err),
    }
}

/// POST /api/v1/admin/shared-drives/add-member — `{drive_id, user_id, role}`.
pub async fn add_member(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    member_change(&admin, request, MemberOp::Add).await
}

/// POST /api/v1/admin/shared-drives/change-role — `{drive_id, user_id, role}`.
pub async fn change_role(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    member_change(&admin, request, MemberOp::Change).await
}

/// POST /api/v1/admin/shared-drives/remove-member — `{drive_id, user_id}`.
/// File cua drive duoc giu nguyen (Req 14.2).
pub async fn remove_member(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    member_change(&admin, request, MemberOp::Remove).await
}

/// Ghi nhat ky tren folder goc cua drive: ai duoc them, doi vai tro hoac go.
pub(crate) async fn record_member_change(
    actor: &User,
    drive: &SharedDrive,
    action: &str,
    user_id: u64,
    old: Option<&str>,
    new: Option<&str>,
) {
    let properties = json!({ "user_id": user_id, "old": old, "new": new });
    ActivityLogService::record_folder(actor, action, drive.root_folder_id, Some(properties)).await;
}

enum MemberOp {
    Add,
    Change,
    Remove,
}

async fn member_change(admin: &User, request: Request, op: MemberOp) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(drive_id) = validate::as_u64(&body, "drive_id") else {
        return Ok(respond::bad_request(messages::required("drive_id")));
    };
    let Some(user_id) = validate::as_u64(&body, "user_id") else {
        return Ok(respond::bad_request(messages::required("user_id")));
    };
    let role = validate::as_str(&body, "role");
    let old = match SharedDriveService::member(drive_id, user_id).await {
        Ok((_, old)) => Some(old),
        Err(DriveError::Db(err)) => return Err(err),
        Err(_) => None,
    };
    let action = match op {
        MemberOp::Add => ACTION_DRIVE_MEMBER_ADDED,
        MemberOp::Change => ACTION_DRIVE_MEMBER_ROLE_CHANGED,
        MemberOp::Remove => ACTION_DRIVE_MEMBER_REMOVED,
    };
    let new = if matches!(op, MemberOp::Remove) { None } else { role };
    let result = match op {
        MemberOp::Remove => {
            on_own_task(move || async move { SharedDriveService::remove_member(drive_id, user_id).await }).await?
        }
        MemberOp::Add | MemberOp::Change => {
            let Some(role) = role else {
                return Ok(respond::bad_request(messages::required("role")));
            };
            if matches!(op, MemberOp::Add) {
                SharedDriveService::add_member(drive_id, user_id, role).await
            } else {
                SharedDriveService::change_role(drive_id, user_id, role).await
            }
        }
    };
    match result {
        Ok(()) => {
            if old != new
                && let Some(drive) = SharedDriveService::find(drive_id).await?
            {
                record_member_change(admin, &drive, action, user_id, old, new).await;
            }
            Ok(respond::ok(
                json!({ "drive_id": drive_id, "user_id": user_id, "role": role }),
            ))
        }
        Err(err) => error_response(err),
    }
}

/// POST /api/v1/admin/shared-drives/quota/set — `{drive_id, quota_bytes}`.
pub async fn set_quota(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(drive_id) = validate::as_u64(&body, "drive_id") else {
        return Ok(respond::bad_request(messages::required("drive_id")));
    };
    let Some(quota_bytes) = validate::as_i64(&body, "quota_bytes") else {
        return Ok(respond::bad_request(messages::required("quota_bytes")));
    };
    if quota_bytes < 0 {
        return Ok(respond::bad_request(messages::in_list("quota_bytes")));
    }
    if let Err(err) = SharedDriveService::set_quota(drive_id, quota_bytes).await {
        return error_response(err);
    }
    match SharedDriveService::find(drive_id).await? {
        Some(drive) => Ok(respond::ok(json!({ "shared_drive": drive_json(&drive).await? }))),
        None => Ok(respond::not_found(messages::not_found("Shared drive"))),
    }
}
