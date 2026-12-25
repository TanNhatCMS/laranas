//! Trang "Nhom cua toi" (docs/ke-hoach-nhom-quan-ly.md, muc 5).
use laravel::auth::Authenticated;
use laravel::http::Redirect;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::shared_drives::drive_json;
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::messages;
use crate::services::role_policy::{GlobalRole, RolePolicy};
use crate::services::shared_drives::{SharedDrive, SharedDriveService};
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

/// POST /api/v1/manager/drives — cac drive trong pham vi, kem dung luong va han muc.
pub async fn index(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    let scope = TeamScope::for_user(user.id).await?;
    let mut drives: Vec<Value> = Vec::new();
    for drive in SharedDriveService::list().await? {
        if scope.contains_drive(drive.id) {
            drives.push(drive_json(&drive).await?);
        }
    }
    Ok(respond::ok(json!({ "drives": drives })))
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
