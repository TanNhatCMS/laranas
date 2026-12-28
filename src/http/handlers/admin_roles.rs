use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::{messages, permissions};

fn is_protected_role(name: &str) -> bool {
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

fn parse_u64_array(body: &Value, key: &str) -> Result<Vec<u64>, Response> {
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

/// POST /api/v1/admin/roles — danh sách vai trò kèm quyền và số người dùng.
pub async fn index(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let search = validate::as_str(&body, "search");
    let roles = permissions::list_roles(search).await?;
    let rows: Vec<Value> = roles
        .into_iter()
        .map(|r| {
            let is_folder = r.name.starts_with("Folder.");
            let is_system = matches!(r.name.as_str(), "admin" | "manager" | "member");
            json!({
                "id": r.id,
                "name": r.name,
                "guard_name": r.guard_name,
                "is_system": is_system,
                "is_folder": is_folder,
                "users_count": r.users_count,
                "permissions": r.permissions,
                "created_at": r.created_at,
            })
        })
        .collect();
    Ok(respond::ok(json!({ "roles": rows })))
}

/// POST /api/v1/admin/roles/create — tạo vai trò mới.
pub async fn store(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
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

    let id = permissions::create_role(&name).await?;
    if !permission_ids.is_empty() {
        permissions::sync_role_permissions(id, &permission_ids).await?;
    }

    Ok(respond::ok_msg(
        "Đã tạo vai trò mới.",
        json!({ "id": id, "name": name }),
    ))
}

/// POST /api/v1/admin/roles/update — đổi tên vai trò tùy chỉnh.
pub async fn update(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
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
    Ok(respond::ok_msg(
        messages::updated("Vai trò"),
        json!({ "id": id, "name": name }),
    ))
}

/// POST /api/v1/admin/roles/sync-permissions — đồng bộ danh sách quyền của vai trò.
pub async fn sync_permissions(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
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
    if permissions::find_role_name(id).await?.is_none() {
        return Ok(respond::bad_request(messages::not_found("Vai trò")));
    }

    permissions::sync_role_permissions(id, &permission_ids).await?;
    Ok(respond::ok_msg(
        messages::updated("Quyền của vai trò"),
        json!({ "id": id, "permission_ids": permission_ids }),
    ))
}

/// POST /api/v1/admin/roles/delete — xóa vai trò tùy chỉnh.
pub async fn destroy(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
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
    Ok(respond::ok_msg(messages::deleted("Vai trò"), json!({ "id": id })))
}
