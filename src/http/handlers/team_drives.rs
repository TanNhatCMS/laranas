//! Trang "Nhom cua toi" (docs/ke-hoach-nhom-quan-ly.md, muc 5).
use laravel::auth::Authenticated;
use laravel::http::Redirect;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::TeamConfig;
use crate::http::handlers::common::on_own_task;
use crate::http::handlers::shared_drives::{drive_json, error_response};
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::activity_log::{ACTION_DRIVE_CREATED, ActivityLogService};
use crate::services::messages;
use crate::services::role_policy::{GlobalRole, RolePolicy};
use crate::services::shared_drives::{DriveError, SharedDrive, SharedDriveService};
use crate::services::team_scope::TeamScope;

/// GET /manager/team — manager hoac admin, nguoi khac ve `/`.
pub async fn page(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let role = RolePolicy::role_of(user.id).await?;
    if role == GlobalRole::Member {
        return Ok(Redirect::to("/").into_response());
    }
    let no_team = TeamScope::for_role(user.id, role).await?.is_empty();
    Ok(inertia::render("manager/Team", props! { no_team }).into_response())
}

/// POST /api/v1/manager/drives — cac drive trong pham vi, kem dung luong va han muc. `creation`:
/// so drive da tu tao va gioi han (`limit: null` voi admin), hoac `null` khi khong duoc tu tao.
pub async fn index(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    let role = RolePolicy::role_of(user.id).await?;
    let scope = TeamScope::for_role(user.id, role).await?;
    let mut drives: Vec<Value> = Vec::new();
    for drive in SharedDriveService::list().await? {
        if scope.contains_drive(drive.id) {
            drives.push(drive_json(&drive).await?);
        }
    }
    let max = TeamConfig::current().manager_max_drives;
    let creation = if role == GlobalRole::Admin {
        json!({ "created": SharedDriveService::created_count(user.id).await?, "limit": null })
    } else if max > 0 {
        json!({ "created": SharedDriveService::created_count(user.id).await?, "limit": max })
    } else {
        Value::Null
    };
    Ok(respond::ok(json!({ "drives": drives, "creation": creation })))
}

/// POST /api/v1/manager/drives/create — `{name}`. Nguoi tao la admin cua drive; Manager bi gioi
/// han so drive va han muc theo `TeamConfig`, admin thi khong.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(name) = validate::as_str(&body, "name") else {
        return Ok(respond::bad_request(messages::required("tên")));
    };
    let is_admin = RolePolicy::role_of(user.id).await? == GlobalRole::Admin;
    let config = TeamConfig::current();
    if !is_admin && config.manager_max_drives <= 0 {
        return Ok(respond::forbidden(messages::drive_creation_disabled()));
    }
    let (name, creator) = (name.to_string(), user.clone());
    let created = on_own_task(move || async move {
        if is_admin {
            return SharedDriveService::create(&name, &creator).await;
        }
        let quota = config.manager_drive_quota_bytes();
        SharedDriveService::create_limited(&name, &creator, config.manager_max_drives, quota).await
    })
    .await?;
    let drive = match created {
        Ok(drive) => drive,
        Err(DriveError::NameTaken) => return Ok(respond::bad_request(messages::drive_name_taken())),
        Err(err) => return error_response(err),
    };
    let value = drive_json(&drive).await?;
    let properties = json!({ "name": drive.name, "quota_bytes": value["quota_bytes"] });
    ActivityLogService::record_folder(&user, ACTION_DRIVE_CREATED, drive.root_folder_id, Some(properties)).await;
    Ok(respond::ok_msg("Đã tạo nhóm.", json!({ "drive": value })))
}

/// Drive `drive_id` cua body neu nam trong pham vi. Drive khong ton tai va drive cua nhom khac tra
/// cung mot 404.
pub(crate) async fn scoped_drive(user: &User, body: &Value) -> laravel::Result<Result<SharedDrive, Response>> {
    let Some(drive_id) = validate::as_u64(body, "drive_id") else {
        return Ok(Err(respond::bad_request(messages::required("drive_id"))));
    };
    let drive = if TeamScope::for_user(user.id).await?.contains_drive(drive_id) {
        SharedDriveService::find(drive_id).await?
    } else {
        None
    };
    Ok(drive.ok_or_else(|| respond::not_found(messages::not_found("Drive"))))
}

/// Vai tro ma Manager duoc cap: khong co `admin` cua drive.
pub(crate) fn grantable_role(body: &Value) -> Result<&'static str, Response> {
    match validate::as_str(body, "role") {
        None => Err(respond::bad_request(messages::required("role"))),
        Some("editor") => Ok("editor"),
        Some("viewer") => Ok("viewer"),
        Some(_) => Err(respond::bad_request(messages::in_list("role"))),
    }
}
