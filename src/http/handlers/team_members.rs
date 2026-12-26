//! Thanh vien cua drive trong nhom. Khong co API them tai khoan co san: Manager dat lai duoc mat
//! khau cua thanh vien, nen tu chon thanh vien la chiem duoc tai khoan bat ky.
use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::auth::role_sets;
use crate::http::handlers::common::on_own_task;
use crate::http::handlers::shared_drives::{error_response, record_member_change};
use crate::http::handlers::team_drives::{grantable_role, scoped_drive};
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::activity_log::{ACTION_DRIVE_MEMBER_REMOVED, ACTION_DRIVE_MEMBER_ROLE_CHANGED};
use crate::services::messages;
use crate::services::shared_drives::{DriveError, SharedDrive, SharedDriveService};

/// POST /api/v1/manager/drives/members — `{drive_id}`. `can_manage` = duoc doi ten, dat lai mat
/// khau, khoa va mo khoa (cung quy tac voi `TeamScope::account_access`).
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let drive = match scoped_drive(&user, &body).await? {
        Ok(drive) => drive,
        Err(response) => return Ok(response),
    };
    let members = match SharedDriveService::members(drive.id).await {
        Ok(members) => members,
        Err(err) => return error_response(err),
    };
    let (admins, managers) = role_sets().await?;
    let drive_admins = SharedDriveService::drive_admin_ids().await?;
    let mut rows: Vec<Value> = Vec::new();
    for (role, people) in [
        ("admin", &members.admin),
        ("editor", &members.editors),
        ("viewer", &members.viewers),
    ] {
        for person in people {
            let protected = [&admins, &managers, &drive_admins]
                .iter()
                .any(|ids| ids.contains(&person.id));
            rows.push(json!({
                "id": person.id,
                "name": person.name,
                "username": person.username,
                "role": role,
                "locked": person.is_disabled(),
                "can_manage": !protected,
            }));
        }
    }
    Ok(respond::ok(json!({ "members": rows })))
}

/// POST /api/v1/manager/drives/members/update — `{drive_id, user_id, role}`, `role` la `editor` hoac
/// `viewer`.
pub async fn update(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let role = match grantable_role(&body) {
        Ok(role) => role,
        Err(response) => return Ok(response),
    };
    let (drive, target, old) = match changeable_member(&user, &body).await? {
        Ok(found) => found,
        Err(response) => return Ok(response),
    };
    let (drive_id, user_id) = (drive.id, target.id);
    if old != role {
        let result =
            on_own_task(move || async move { SharedDriveService::change_role(drive_id, user_id, role).await }).await?;
        if let Err(err) = result {
            return error_response(err);
        }
        record_member_change(
            &user,
            &drive,
            ACTION_DRIVE_MEMBER_ROLE_CHANGED,
            user_id,
            Some(old),
            Some(role),
        )
        .await;
    }
    Ok(respond::ok(
        json!({ "drive_id": drive_id, "user_id": user_id, "role": role }),
    ))
}

/// POST /api/v1/manager/drives/members/delete — `{drive_id, user_id}`. File va tai khoan giu nguyen.
pub async fn destroy(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let (drive, target, old) = match changeable_member(&user, &body).await? {
        Ok(found) => found,
        Err(response) => return Ok(response),
    };
    if target.is_disabled() {
        // Ra khoi drive roi thi Manager khong con mo khoa duoc.
        return Ok(respond::bad_request(messages::unlock_before_removal()));
    }
    let (drive_id, user_id) = (drive.id, target.id);
    let result = on_own_task(move || async move { SharedDriveService::remove_member(drive_id, user_id).await }).await?;
    if let Err(err) = result {
        return error_response(err);
    }
    record_member_change(&user, &drive, ACTION_DRIVE_MEMBER_REMOVED, user_id, Some(old), None).await;
    Ok(respond::ok(json!({ "drive_id": drive_id, "user_id": user_id })))
}

/// Drive trong pham vi, thanh vien va vai tro hien tai; nguoi dang la `admin` cua drive -> 403.
async fn changeable_member(
    user: &User,
    body: &Value,
) -> laravel::Result<Result<(SharedDrive, User, &'static str), Response>> {
    let drive = match scoped_drive(user, body).await? {
        Ok(drive) => drive,
        Err(response) => return Ok(Err(response)),
    };
    let Some(user_id) = validate::as_u64(body, "user_id") else {
        return Ok(Err(respond::bad_request(messages::required("user_id"))));
    };
    Ok(match SharedDriveService::member(drive.id, user_id).await {
        Ok((_, "admin")) => Err(respond::forbidden(messages::permission_denied())),
        Ok((target, role)) => Ok((drive, target, role)),
        // Cung mot loi cho tai khoan khong ton tai va nguoi ngoai drive.
        Err(DriveError::UserNotFound) => return error_response(DriveError::NotMember).map(Err),
        Err(err) => return error_response(err).map(Err),
    })
}
