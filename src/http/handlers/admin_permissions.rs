use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::activity_log::{ACTION_PERMISSION_DELETED, ActivityLogService, SUBJECT_TYPE_PERMISSION};
use crate::services::system_permissions::{self, CATALOG};
use crate::services::{messages, permissions};

/// POST /api/v1/admin/permissions — danh mục quyền hệ thống theo thứ tự hiển thị, rồi tới các quyền
/// cũ không còn dùng (`in_catalog = false`, chỉ xóa được).
pub async fn index(Authenticated(_admin): Authenticated<User>) -> respond::ApiResult {
    system_permissions::ensure_catalog().await?;
    let mut rows = permissions::list_permissions(None).await?;
    rows.sort_by_key(|row| {
        CATALOG
            .iter()
            .position(|permission| permission.name == row.name)
            .unwrap_or(CATALOG.len())
    });
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            let known = system_permissions::find(&row.name);
            json!({
                "id": row.id,
                "name": row.name,
                "label": known.map_or(row.name.as_str(), |permission| permission.label),
                "group": known.map_or("Không còn dùng", |permission| permission.group),
                "description": known.map(|permission| permission.description),
                "implies": known.and_then(|permission| permission.implies),
                "in_catalog": known.is_some(),
                "roles_count": row.roles_count,
                "users_count": row.users_count,
                "roles": row.roles,
            })
        })
        .collect();
    Ok(respond::ok(json!({ "permissions": rows })))
}

/// POST /api/v1/admin/permissions/delete — xóa quyền cũ không thuộc danh mục.
pub async fn destroy(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "id") else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(name) = permissions::find_permission_name(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Quyền")));
    };
    if name.starts_with("Folder.") || system_permissions::find(&name).is_some() {
        return Ok(respond::bad_request(
            "Không thể xóa quyền hệ thống hoặc quyền thư mục.".to_string(),
        ));
    }

    permissions::delete_permission(id).await?;
    ActivityLogService::record_subject(
        Some(admin.id),
        ACTION_PERMISSION_DELETED,
        SUBJECT_TYPE_PERMISSION,
        id,
        Some(json!({ "name": name })),
    )
    .await;
    Ok(respond::ok_msg(messages::deleted("Quyền"), json!({ "id": id })))
}
