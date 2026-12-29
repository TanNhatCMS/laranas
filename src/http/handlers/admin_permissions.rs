use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::activity_log::{
    ACTION_PERMISSION_CREATED, ACTION_PERMISSION_DELETED, ACTION_PERMISSION_RENAMED, ActivityLogService,
    SUBJECT_TYPE_PERMISSION,
};
use crate::services::{messages, permissions};

fn is_protected_permission(name: &str) -> bool {
    name.starts_with("Folder.")
}

fn validate_permission_name(raw: Option<&str>) -> Result<String, Response> {
    let Some(name) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(respond::bad_request(messages::required("Tên quyền")));
    };
    if name.len() > 125 {
        return Err(respond::bad_request(messages::max("Tên quyền", 125)));
    }
    if name.starts_with("Folder.") {
        return Err(respond::bad_request(
            "Không thể dùng tiền tố 'Folder.' cho quyền tùy chỉnh.".to_string(),
        ));
    }
    Ok(name.to_string())
}

/// POST /api/v1/admin/permissions — danh sách quyền.
pub async fn index(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let search = validate::as_str(&body, "search");
    let perms = permissions::list_permissions(search).await?;
    let rows: Vec<Value> = perms
        .into_iter()
        .map(|p| {
            let is_folder = is_protected_permission(&p.name);
            json!({
                "id": p.id,
                "name": p.name,
                "guard_name": p.guard_name,
                "is_folder": is_folder,
                "roles_count": p.roles_count,
                "users_count": p.users_count,
                "roles": p.roles,
                "created_at": p.created_at,
            })
        })
        .collect();
    Ok(respond::ok(json!({ "permissions": rows })))
}

/// POST /api/v1/admin/permissions/create — tạo quyền mới.
pub async fn store(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let name = match validate_permission_name(validate::as_str(&body, "name")) {
        Ok(name) => name,
        Err(resp) => return Ok(resp),
    };
    if permissions::permission_id_by_name(&name).await?.is_some() {
        return Ok(respond::bad_request(messages::unique("Quyền")));
    }

    let id = permissions::create_permission(&name).await?;
    ActivityLogService::record_subject(
        Some(admin.id),
        ACTION_PERMISSION_CREATED,
        SUBJECT_TYPE_PERMISSION,
        id,
        Some(json!({ "name": name })),
    )
    .await;
    Ok(respond::ok_msg("Đã tạo quyền mới.", json!({ "id": id, "name": name })))
}

/// POST /api/v1/admin/permissions/update — đổi tên quyền tùy chỉnh.
pub async fn update(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "id") else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let name = match validate_permission_name(validate::as_str(&body, "name")) {
        Ok(name) => name,
        Err(resp) => return Ok(resp),
    };
    let Some(current_name) = permissions::find_permission_name(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Quyền")));
    };
    if is_protected_permission(&current_name) {
        return Ok(respond::bad_request(
            "Không thể đổi tên quyền thư mục tự động.".to_string(),
        ));
    }
    if let Some(existing_id) = permissions::permission_id_by_name(&name).await?
        && existing_id != id
    {
        return Ok(respond::bad_request(messages::unique("Quyền")));
    }

    permissions::rename_permission(id, &name).await?;
    ActivityLogService::record_subject(
        Some(admin.id),
        ACTION_PERMISSION_RENAMED,
        SUBJECT_TYPE_PERMISSION,
        id,
        Some(json!({ "from": current_name, "to": name })),
    )
    .await;
    Ok(respond::ok_msg(
        messages::updated("Quyền"),
        json!({ "id": id, "name": name }),
    ))
}

/// POST /api/v1/admin/permissions/delete — xóa quyền tùy chỉnh.
pub async fn destroy(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "id") else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(current_name) = permissions::find_permission_name(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Quyền")));
    };
    if is_protected_permission(&current_name) {
        return Ok(respond::bad_request("Không thể xóa quyền thư mục tự động.".to_string()));
    }

    permissions::delete_permission(id).await?;
    ActivityLogService::record_subject(
        Some(admin.id),
        ACTION_PERMISSION_DELETED,
        SUBJECT_TYPE_PERMISSION,
        id,
        Some(json!({ "name": current_name })),
    )
    .await;
    Ok(respond::ok_msg(messages::deleted("Quyền"), json!({ "id": id })))
}
