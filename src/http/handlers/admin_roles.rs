use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::admin_permissions::{catalog_query, page_meta, refused, valid_id};
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::activity_log::{
    ACTION_ROLE_CREATED, ACTION_ROLE_DELETED, ACTION_ROLE_PERMISSIONS_CHANGED, ACTION_ROLE_RENAMED, ActivityLogService,
    SUBJECT_TYPE_ROLE,
};
use crate::services::permissions::{MAX_NAME_CHARS, is_folder_entry, is_system_role};
use crate::services::{messages, permissions};

/// So quyen toi da gan cho mot vai tro trong mot yeu cau.
const MAX_PERMISSION_IDS: usize = 500;

fn is_protected_role(name: &str) -> bool {
    is_system_role(name) || is_folder_entry(name)
}

fn validate_role_name(raw: Option<&str>) -> Result<&str, Response> {
    let Some(name) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(respond::bad_request(messages::required("Tên vai trò")));
    };
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(respond::bad_request(messages::max("Tên vai trò", MAX_NAME_CHARS)));
    }
    if name.contains(char::is_control) {
        return Err(respond::bad_request(messages::invalid_characters("Tên vai trò")));
    }
    // Ten vai tro thu muc `Folder.{id}.{role}` duoc doc bang cach tach theo dau cham.
    if name.contains('.') {
        return Err(respond::bad_request(messages::role_name_has_dot()));
    }
    if is_system_role(&name.to_lowercase()) {
        return Err(respond::bad_request(messages::role_name_reserved()));
    }
    Ok(name)
}

fn permission_ids(body: &Value) -> Result<Vec<u64>, Response> {
    let Some(items) = body.get("permission_ids").and_then(Value::as_array) else {
        return Err(respond::bad_request(messages::array("Danh sách quyền")));
    };
    if items.len() > MAX_PERMISSION_IDS {
        return Err(respond::bad_request(messages::too_many_permissions(MAX_PERMISSION_IDS)));
    }
    items
        .iter()
        .map(|item| {
            item.as_u64()
                .ok_or_else(|| respond::bad_request(messages::numeric("ID quyền")))
        })
        .collect()
}

async fn log(admin: &User, action: &str, role_id: u64, properties: Value) {
    ActivityLogService::record_subject(Some(admin.id), action, SUBJECT_TYPE_ROLE, role_id, Some(properties)).await;
}

/// POST /api/v1/admin/roles — `{search?, kind?: all|system|custom|folder, page?, per_page?}`.
pub async fn index(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let query = match catalog_query(&body) {
        Ok(query) => query,
        Err(resp) => return Ok(resp),
    };
    let page = permissions::list_roles(&query).await?;
    let rows: Vec<Value> = page
        .items
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "name": r.name,
                "guard_name": r.guard_name,
                "is_system": is_system_role(&r.name),
                "is_folder": is_folder_entry(&r.name),
                "users_count": r.users_count,
                "permissions": r.permissions,
                "created_at": r.created_at,
            })
        })
        .collect();
    Ok(respond::ok(page_meta("roles", rows, page.total, &query)))
}

/// POST /api/v1/admin/roles/create — tạo vai trò mới.
pub async fn store(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let name = match validate_role_name(validate::as_str(&body, "name")) {
        Ok(name) => name,
        Err(resp) => return Ok(resp),
    };
    let ids = match body.get("permission_ids") {
        None | Some(Value::Null) => Vec::new(),
        Some(_) => match permission_ids(&body) {
            Ok(ids) => ids,
            Err(resp) => return Ok(resp),
        },
    };

    let created = match permissions::create_role(name, &ids).await? {
        Ok(created) => created,
        Err(refusal) => return Ok(refused(refusal, "Vai trò")),
    };
    log(
        &admin,
        ACTION_ROLE_CREATED,
        created.role_id,
        json!({ "name": name, "permissions": created.new }),
    )
    .await;
    Ok(respond::ok_msg(
        "Đã tạo vai trò mới.",
        json!({ "id": created.role_id, "name": name }),
    ))
}

/// POST /api/v1/admin/roles/update — đổi tên vai trò tùy chỉnh.
pub async fn update(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let id = match valid_id(&body) {
        Ok(id) => id,
        Err(resp) => return Ok(resp),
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
            "Không thể đổi tên vai trò hệ thống hoặc vai trò thư mục.",
        ));
    }

    if let Err(refusal) = permissions::rename_role(id, name).await? {
        return Ok(refused(refusal, "Vai trò"));
    }
    if current_name != name {
        log(
            &admin,
            ACTION_ROLE_RENAMED,
            id,
            json!({ "old": current_name, "new": name }),
        )
        .await;
    }
    Ok(respond::ok_msg(
        messages::updated("Vai trò"),
        json!({ "id": id, "name": name }),
    ))
}

/// POST /api/v1/admin/roles/sync-permissions — đồng bộ danh sách quyền của vai trò.
pub async fn sync_permissions(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let id = match valid_id(&body) {
        Ok(id) => id,
        Err(resp) => return Ok(resp),
    };
    let ids = match permission_ids(&body) {
        Ok(ids) => ids,
        Err(resp) => return Ok(resp),
    };
    let Some(name) = permissions::find_role_name(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Vai trò")));
    };
    // Quyen cua vai tro thu muc do `Folder::init_authored_folder` dat va khong co gi dat lai.
    if is_folder_entry(&name) {
        return Ok(respond::bad_request(messages::folder_role_permissions_locked()));
    }

    let change = match permissions::sync_role_permissions(id, &ids).await? {
        Ok(change) => change,
        Err(refusal) => return Ok(refused(refusal, "Vai trò")),
    };
    if change.old != change.new {
        log(
            &admin,
            ACTION_ROLE_PERMISSIONS_CHANGED,
            id,
            json!({ "name": name, "old": change.old, "new": change.new }),
        )
        .await;
    }
    Ok(respond::ok_msg(
        messages::updated("Quyền của vai trò"),
        json!({ "id": id, "permission_ids": ids }),
    ))
}

/// POST /api/v1/admin/roles/delete — xóa vai trò tùy chỉnh.
pub async fn destroy(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let id = match valid_id(&body) {
        Ok(id) => id,
        Err(resp) => return Ok(resp),
    };
    let Some(current_name) = permissions::find_role_name(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Vai trò")));
    };
    if is_protected_role(&current_name) {
        return Ok(respond::bad_request(
            "Không thể xóa vai trò hệ thống hoặc vai trò thư mục.",
        ));
    }

    let users_count = permissions::count_users_with_role(&current_name).await?;
    permissions::delete_role(id).await?;
    log(
        &admin,
        ACTION_ROLE_DELETED,
        id,
        json!({ "name": current_name, "users_count": users_count }),
    )
    .await;
    Ok(respond::ok_msg(messages::deleted("Vai trò"), json!({ "id": id })))
}
