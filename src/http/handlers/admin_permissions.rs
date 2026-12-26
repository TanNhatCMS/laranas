use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::activity_log::{
    ACTION_PERMISSION_CREATED, ACTION_PERMISSION_DELETED, ACTION_PERMISSION_RENAMED, ActivityLogService,
    SUBJECT_TYPE_PERMISSION,
};
use crate::services::permissions::{CatalogKind, CatalogQuery, CatalogRefusal, MAX_NAME_CHARS, is_folder_entry};
use crate::services::{messages, permissions};

const DEFAULT_PER_PAGE: i64 = 20;
const MAX_PER_PAGE: i64 = 500;

/// `{search?, kind?, page?, per_page?}` cua hai danh muc vai tro va quyen.
pub(super) fn catalog_query(body: &Value) -> Result<CatalogQuery, Response> {
    let kind = match validate::as_str(body, "kind") {
        None => CatalogKind::All,
        Some(raw) => CatalogKind::parse(raw).ok_or_else(|| respond::bad_request(messages::in_list("Loại")))?,
    };
    let search = validate::as_str(body, "search").unwrap_or_default().trim().to_string();
    if search.contains(char::is_control) {
        return Err(respond::bad_request(messages::invalid_characters("Từ khóa")));
    }
    Ok(CatalogQuery {
        search,
        kind,
        page: validate::as_i64(body, "page").unwrap_or(1).clamp(1, 1_000_000),
        per_page: validate::as_i64(body, "per_page")
            .unwrap_or(DEFAULT_PER_PAGE)
            .clamp(1, MAX_PER_PAGE),
    })
}

pub(super) fn page_meta(key: &str, rows: Vec<Value>, total: i64, query: &CatalogQuery) -> Value {
    json!({ key: rows, "total": total, "page": query.page, "per_page": query.per_page })
}

/// `id` trong body; so vuot BIGINT la loi cua client, khong phai 500.
pub(super) fn valid_id(body: &Value) -> Result<u64, Response> {
    let id = validate::as_u64(body, "id").ok_or_else(|| respond::bad_request(messages::required("ID")))?;
    if i64::try_from(id).is_err() {
        return Err(respond::bad_request(messages::exists("ID")));
    }
    Ok(id)
}

pub(super) fn refused(refusal: CatalogRefusal, subject: &str) -> Response {
    respond::bad_request(match refusal {
        CatalogRefusal::NameTaken => messages::unique(subject),
        CatalogRefusal::PermissionNotAssignable => messages::permission_not_assignable(),
    })
}

fn validate_permission_name(raw: Option<&str>) -> Result<&str, Response> {
    let Some(name) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(respond::bad_request(messages::required("Tên quyền")));
    };
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(respond::bad_request(messages::max("Tên quyền", MAX_NAME_CHARS)));
    }
    // PostgreSQL khong luu duoc ky tu NUL.
    if name.contains(char::is_control) {
        return Err(respond::bad_request(messages::invalid_characters("Tên quyền")));
    }
    if is_folder_entry(name) {
        return Err(respond::bad_request(
            "Không thể dùng tiền tố 'Folder.' cho quyền tùy chỉnh.",
        ));
    }
    Ok(name)
}

async fn log(admin: &User, action: &str, permission_id: u64, properties: Value) {
    ActivityLogService::record_subject(
        Some(admin.id),
        action,
        SUBJECT_TYPE_PERMISSION,
        permission_id,
        Some(properties),
    )
    .await;
}

/// POST /api/v1/admin/permissions — `{search?, kind?: all|custom|folder, page?, per_page?}`.
pub async fn index(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let query = match catalog_query(&body) {
        Ok(query) => query,
        Err(resp) => return Ok(resp),
    };
    let page = permissions::list_permissions(&query).await?;
    let rows: Vec<Value> = page
        .items
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "guard_name": p.guard_name,
                "is_folder": is_folder_entry(&p.name),
                "roles_count": p.roles.len(),
                "users_count": p.users_count,
                "roles": p.roles,
                "created_at": p.created_at,
            })
        })
        .collect();
    Ok(respond::ok(page_meta("permissions", rows, page.total, &query)))
}

/// POST /api/v1/admin/permissions/create — tạo quyền mới.
pub async fn store(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let name = match validate_permission_name(validate::as_str(&body, "name")) {
        Ok(name) => name,
        Err(resp) => return Ok(resp),
    };

    let id = match permissions::create_permission(name).await? {
        Ok(id) => id,
        Err(refusal) => return Ok(refused(refusal, "Quyền")),
    };
    log(&admin, ACTION_PERMISSION_CREATED, id, json!({ "name": name })).await;
    Ok(respond::ok_msg("Đã tạo quyền mới.", json!({ "id": id, "name": name })))
}

/// POST /api/v1/admin/permissions/update — đổi tên quyền tùy chỉnh.
pub async fn update(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let id = match valid_id(&body) {
        Ok(id) => id,
        Err(resp) => return Ok(resp),
    };
    let name = match validate_permission_name(validate::as_str(&body, "name")) {
        Ok(name) => name,
        Err(resp) => return Ok(resp),
    };
    let Some(current_name) = permissions::find_permission_name(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Quyền")));
    };
    if is_folder_entry(&current_name) {
        return Ok(respond::bad_request("Không thể đổi tên quyền thư mục tự động."));
    }

    if let Err(refusal) = permissions::rename_permission(id, name).await? {
        return Ok(refused(refusal, "Quyền"));
    }
    if current_name != name {
        log(
            &admin,
            ACTION_PERMISSION_RENAMED,
            id,
            json!({ "old": current_name, "new": name }),
        )
        .await;
    }
    Ok(respond::ok_msg(
        messages::updated("Quyền"),
        json!({ "id": id, "name": name }),
    ))
}

/// POST /api/v1/admin/permissions/delete — xóa quyền tùy chỉnh.
pub async fn destroy(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let id = match valid_id(&body) {
        Ok(id) => id,
        Err(resp) => return Ok(resp),
    };
    let Some(current_name) = permissions::find_permission_name(id).await? else {
        return Ok(respond::bad_request(messages::not_found("Quyền")));
    };
    if is_folder_entry(&current_name) {
        return Ok(respond::bad_request("Không thể xóa quyền thư mục tự động."));
    }

    permissions::delete_permission(id).await?;
    log(&admin, ACTION_PERMISSION_DELETED, id, json!({ "name": current_name })).await;
    Ok(respond::ok_msg(messages::deleted("Quyền"), json!({ "id": id })))
}
