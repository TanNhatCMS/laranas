use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::activity_log::{
    ACTION_ROLE_CREATED, ACTION_ROLE_DELETED, ACTION_ROLE_PERMISSIONS_SYNCED, ACTION_ROLE_RENAMED, ActivityLogService,
    SUBJECT_TYPE_ROLE,
};
use crate::services::{messages, permissions, system_permissions};

pub(crate) fn is_protected_role(name: &str) -> bool {
    matches!(name, "admin" | "manager" | "member") || name.starts_with("Folder.")
}

fn validate_role_name(raw: Option<&str>) -> Result<String, Response> {
    let Some(name) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(respond::bad_request(messages::required("Tên vai trò")));
    };
    if name.len() > 125 {
        return Err(respond::bad_request(messages::max("Tên vai trò", 125)));
    }
    if name.starts_with("Folder.") {
        return Err(respond::bad_request(
            "Không thể dùng tiền tố 'Folder.' cho vai trò tùy chỉnh.".to_string(),
        ));
    }
    Ok(name.to_string())
}

pub(crate) fn parse_u64_array(body: &Value, key: &str) -> Result<Vec<u64>, Response> {
    let Some(val) = body.get(key) else {
        return Ok(Vec::new());
    };
    let Some(items) = val.as_array() else {
        return Err(respond::bad_request(messages::array(key)));
    };
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item.as_u64() else {
            return Err(respond::bad_request(messages::numeric(key)));
        };
        ids.push(id);
    }
    Ok(ids)
}

/// Bỏ id trùng; mọi id phải là quyền trong danh mục hệ thống. Quyền thư mục (`Folder.*`) chỉ được
/// gán qua vai trò thư mục.
pub(crate) async fn checked_permission_ids(ids: Vec<u64>) -> laravel::Result<Result<Vec<u64>, Response>> {
    let mut unique = ids;
    unique.sort_unstable();
    unique.dedup();
    let names = permissions::permission_names(&unique).await?;
    for id in &unique {
        match names.get(id) {
            None => return Ok(Err(respond::bad_request(messages::not_found("Quyền")))),
            Some(name) if system_permissions::find(name).is_none() => {
                return Ok(Err(respond::bad_request(
                    "Chỉ gán được quyền trong danh mục quyền hệ thống.".to_string(),
                )));
            }
            Some(_) => {}
        }
    }
    Ok(Ok(unique))
}

/// POST /api/v1/admin/roles — vai trò hệ thống và tùy chỉnh, kèm quyền và số người dùng.
pub async fn index(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let search = validate::as_str(&body, "search");
    let roles = permissions::list_roles(search).await?;
    let rows: Vec<Value> = roles
        .into_iter()
        .map(|r| {
            let is_system = matches!(r.name.as_str(), "admin" | "manager" | "member");
            json!({
                "id": r.id,
                "name": r.name,
                "guard_name": r.guard_name,
                "is_system": is_system,
                "users_count": r.users_count,
                "permissions": r.permissions,
                "created_at": r.created_at,
            })
        })
        .collect();
    Ok(respond::ok(json!({ "roles": rows })))
}

/// POST /api/v1/admin/roles/create — tạo vai trò mới.
pub async fn store(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let name = match validate_role_name(validate::as_str(&body, "name")) {
        Ok(name) => name,
        Err(resp) => return Ok(resp),
    };
    if permissions::role_id_by_name(&name).await?.is_some() {
        return Ok(respond::bad_request(messages::unique("Vai trò")));
    }
    let permission_ids = match parse_u64_array(&body, "permission_ids") {
        Ok(ids) => ids,
        Err(resp) => return Ok(resp),
    };
    let permission_ids = match checked_permission_ids(permission_ids).await? {
        Ok(ids) => ids,
        Err(resp) => return Ok(resp),
    };

    // Một transaction: không để lại vai trò thiếu quyền khi bước gán quyền lỗi. Tạo trùng tên
    // cùng lúc thì lần sau vướng unique index (name, guard_name) và trả 400 như kiểm tra ở trên.
    let created = db::transaction(async |_tx| {
        let id = permissions::create_role(&name).await?;
        if !permission_ids.is_empty() {
            permissions::sync_role_permissions(id, &permission_ids).await?;
        }
        Ok(id)
    })
    .await;
    let id = match created {
        Ok(id) => id,
        Err(error) if db::is_unique_violation(&error) => {
            return Ok(respond::bad_request(messages::unique("Vai trò")));
        }
        Err(error) => return Err(error),
    };
    ActivityLogService::record_subject(
        Some(admin.id),
        ACTION_ROLE_CREATED,
        SUBJECT_TYPE_ROLE,
        id,
        Some(json!({ "name": name, "permission_ids": permission_ids })),
    )
    .await;

    Ok(respond::ok_msg(
        "Đã tạo vai trò mới.",
        json!({ "id": id, "name": name }),
    ))
}

/// POST /api/v1/admin/roles/update — đổi tên vai trò tùy chỉnh.
pub async fn update(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "id") else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let name = match validate_role_name(validate::as_str(&body, "name")) {
        Ok(name) => name,
        Err(resp) => return Ok(resp),
    };
    let Some(current_name) = permissions::find_role_name(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Vai trò")));
    };
    if is_protected_role(&current_name) {
        return Ok(respond::bad_request(
            "Không thể đổi tên vai trò hệ thống hoặc vai trò thư mục.".to_string(),
        ));
    }
    if let Some(existing_id) = permissions::role_id_by_name(&name).await?
        && existing_id != id
    {
        return Ok(respond::bad_request(messages::unique("Vai trò")));
    }

    permissions::rename_role(id, &name).await?;
    ActivityLogService::record_subject(
        Some(admin.id),
        ACTION_ROLE_RENAMED,
        SUBJECT_TYPE_ROLE,
        id,
        Some(json!({ "from": current_name, "to": name, "old": current_name, "new": name })),
    )
    .await;
    Ok(respond::ok_msg(
        messages::updated("Vai trò"),
        json!({ "id": id, "name": name }),
    ))
}

/// POST /api/v1/admin/roles/sync-permissions — đồng bộ danh sách quyền của vai trò.
pub async fn sync_permissions(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "id") else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    if body.get("permission_ids").and_then(|v| v.as_array()).is_none() {
        return Ok(respond::bad_request(messages::array("permission_ids")));
    }
    let permission_ids = match parse_u64_array(&body, "permission_ids") {
        Ok(ids) => ids,
        Err(resp) => return Ok(resp),
    };
    let Some(current_name) = permissions::find_role_name(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Vai trò")));
    };
    // Vai trò thư mục quyết định quyền trên từng thư mục (`check_folder_permission`), nên chỉ đổi
    // qua chia sẻ thư mục. `admin` luôn có đủ quyền nên không có gì để gán; `manager` vẫn gán được.
    if current_name.starts_with("Folder.") {
        return Ok(respond::bad_request(
            "Không thể sửa quyền của vai trò thư mục.".to_string(),
        ));
    }
    if current_name == "admin" {
        return Ok(respond::bad_request("Vai trò admin luôn có đủ quyền.".to_string()));
    }
    let permission_ids = match checked_permission_ids(permission_ids).await? {
        Ok(ids) => ids,
        Err(resp) => return Ok(resp),
    };

    let old: Vec<String> = permissions::list_roles(None)
        .await?
        .into_iter()
        .find(|role| role.id == id)
        .map(|role| role.permissions.into_iter().map(|permission| permission.name).collect())
        .unwrap_or_default();
    permissions::sync_role_permissions(id, &permission_ids).await?;
    let new = permissions::access_names(&[], &permission_ids).await?["permissions"].take();
    ActivityLogService::record_subject(
        Some(admin.id),
        ACTION_ROLE_PERMISSIONS_SYNCED,
        SUBJECT_TYPE_ROLE,
        id,
        Some(json!({ "name": current_name, "permission_ids": permission_ids, "old": old, "new": new })),
    )
    .await;
    Ok(respond::ok_msg(
        messages::updated("Quyền của vai trò"),
        json!({ "id": id, "permission_ids": permission_ids }),
    ))
}

/// POST /api/v1/admin/roles/delete — xóa vai trò tùy chỉnh.
pub async fn destroy(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(id) = validate::as_u64(&body, "id") else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(current_name) = permissions::find_role_name(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Vai trò")));
    };
    if is_protected_role(&current_name) {
        return Ok(respond::bad_request(
            "Không thể xóa vai trò hệ thống hoặc vai trò thư mục.".to_string(),
        ));
    }

    permissions::delete_role(id).await?;
    ActivityLogService::record_subject(
        Some(admin.id),
        ACTION_ROLE_DELETED,
        SUBJECT_TYPE_ROLE,
        id,
        Some(json!({ "name": current_name })),
    )
    .await;
    Ok(respond::ok_msg(messages::deleted("Vai trò"), json!({ "id": id })))
}
