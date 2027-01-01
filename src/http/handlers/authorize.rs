use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{respond, serialize, validate};
use crate::models::{Folder, User};
use crate::services::access_grants::{self, Object};
use crate::services::activity_log::{ACTION_SHARE_REVOKED, ACTION_SHARED, ActivityLogService};
use crate::services::messages;
use crate::services::sharing::Denied;

/// POST /api/v1/admin/folder/add-user — gan user vao folder (de quy xuong
/// con). Role hieu luc = cao nhat trong list (admin > editor > viewer).
/// Loi 1 item -> `{success:false, message}` voi status 200 (nhu goc).
pub async fn add_user_to_folder(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(items) = body.get("authorization").and_then(|v| v.as_array()) else {
        return Ok(respond::bad_request(messages::required("authorization")));
    };
    let mut result = Vec::new();
    for item in items {
        let outcome = add_one(&admin, item).await;
        match outcome {
            Ok(entry) => result.push(entry),
            Err(message) => {
                return Ok(Json(json!({ "success": false, "message": message })).into_response());
            }
        }
    }
    Ok(respond::ok_msg(
        "Users has been added to folders successfully.",
        json!(result),
    ))
}

async fn add_one(admin: &User, item: &Value) -> Result<Value, String> {
    let user_id = item
        .get("user_id")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| messages::required("user_id"))?;
    let folder_id = item
        .get("folder_id")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| messages::required("Thư mục"))?;
    let roles_csv = match item.get("role") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(","),
        _ => return Err(messages::required("role")),
    };
    validate::check_csv_values(&roles_csv, &crate::models::ROLES, "role")?;
    let user = User::find(user_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| messages::exists("user_id"))?;
    let folder = Folder::find_alive(folder_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| messages::exists("Thư mục"))?;

    let roles: Vec<&str> = roles_csv.split(',').map(str::trim).collect();
    let role = if roles.contains(&"admin") {
        "admin"
    } else if roles.contains(&"editor") {
        "editor"
    } else {
        "viewer"
    };
    let old = direct_relation(&folder, &user).await?;
    folder
        .assign_roles_to_user(&user, role)
        .await
        .map_err(|e| e.to_string())?;
    log_change(admin, ACTION_SHARED, &folder, &user, old).await?;

    Ok(json!({
        "user": { "id": user.id, "name": user.name },
        "role": item.get("role").cloned().unwrap_or(Value::Null),
        "folder": folder_id,
    }))
}

async fn direct_relation(folder: &Folder, user: &User) -> Result<Option<&'static str>, String> {
    Ok(access_grants::grant_of(Object::Folder(folder.id), user.id)
        .await
        .map_err(|e| e.to_string())?
        .map(|grant| grant.relation.as_str()))
}

/// Ghi nhat ky khi quan he cap thang thuc su doi.
async fn log_change(
    admin: &User,
    action: &str,
    folder: &Folder,
    user: &User,
    old: Option<&'static str>,
) -> Result<(), String> {
    let new = direct_relation(folder, user).await?;
    if old != new {
        let properties = json!({ "user_id": user.id, "user_name": user.name, "old": old, "new": new });
        ActivityLogService::record_folder(admin, action, folder.id, Some(properties)).await;
    }
    Ok(())
}

/// POST /api/v1/admin/folder/remove-user — go user khoi folder (de quy).
pub async fn remove_user_from_folder(
    Authenticated(admin): Authenticated<User>,
    request: Request,
) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(items) = body.get("authorization").and_then(|v| v.as_array()) else {
        return Ok(respond::bad_request(messages::required("authorization")));
    };
    let mut result = Vec::new();
    for item in items {
        let outcome = remove_one(&admin, item).await;
        match outcome {
            Ok(entry) => result.push(entry),
            Err(message) => {
                return Ok(Json(json!({ "success": false, "message": message })).into_response());
            }
        }
    }
    Ok(respond::ok_msg(messages::user_removed_from_folder(), json!(result)))
}

async fn remove_one(admin: &User, item: &Value) -> Result<Value, String> {
    let user_id = item
        .get("user_id")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| messages::required("user_id"))?;
    let folder_id = item
        .get("folder_id")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| messages::required("Thư mục"))?;
    let roles_csv = match item.get("role") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(","),
        _ => return Err(messages::required("role")),
    };
    validate::check_csv_values(&roles_csv, &crate::models::ROLES, "role")?;
    let user = User::find(user_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| messages::exists("user_id"))?;
    let folder = Folder::find_alive(folder_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| messages::exists("Thư mục"))?;

    let old = direct_relation(&folder, &user).await?;
    for role in roles_csv.split(',').map(str::trim) {
        folder
            .remove_roles_from_user(&user, role)
            .await
            .map_err(|e| e.to_string())?;
    }
    // Quyền kế thừa không gỡ được ở thư mục con: báo rõ thay vì trả thành công mà người đó vẫn vào được.
    if old.is_none()
        && access_grants::folder_relation(user.id, folder.id)
            .await
            .map_err(|e| e.to_string())?
            .is_some()
    {
        return Err(Denied::InheritedOnly.message());
    }
    log_change(admin, ACTION_SHARE_REVOKED, &folder, &user, old).await?;
    Ok(json!({
        "user": { "id": user.id, "name": user.name },
        "role": item.get("role").cloned().unwrap_or(Value::Null),
        "folder": folder_id,
    }))
}

/// POST /api/v1/admin/folder/list-user — tra truc tiep `data = members()` =
/// `{admin, editors, viewers}`. Folder khong thay -> `{success:false,
/// message: "Folder not found."}` (200, nhu goc).
pub async fn list_user_in_folder(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(folder_id) = validate::as_u64(&body, "folder_id") else {
        return Ok(respond::bad_request(messages::required("Thư mục")));
    };
    let Some(folder) = Folder::find_with_trashed(folder_id).await? else {
        return Ok(Json(json!({ "success": false, "message": "Folder not found." })).into_response());
    };
    let members = folder.members().await?;
    Ok(respond::ok(serialize::members_json(&members)))
}

/// POST /api/v1/admin/folder/home — cay folder de quy tu con cua Home (`Folder::home_id`), moi node
/// co `childrens` (giu nguyen ten field goc, sai chinh ta).
pub async fn folders_home(Authenticated(admin): Authenticated<User>, _request: Request) -> respond::ApiResult {
    let all = Folder::query()
        .filter(Folder::deleted_at.is_null())
        .order_by(Folder::id)
        .get()
        .await?;
    let mut by_parent: std::collections::HashMap<Option<u64>, Vec<&Folder>> = std::collections::HashMap::new();
    for folder in &all {
        by_parent.entry(folder.folder_id).or_default().push(folder);
    }
    let mut trees = Vec::new();
    let home_id = Folder::home_id().await?;
    for folder in home_id
        .and_then(|id| by_parent.get(&Some(id)))
        .cloned()
        .unwrap_or_default()
    {
        trees.push(home_node(folder, &by_parent, &admin).await?);
    }
    Ok(respond::ok_msg("Folders home.", json!(trees)))
}

fn home_node<'a>(
    folder: &'a Folder,
    by_parent: &'a std::collections::HashMap<Option<u64>, Vec<&'a Folder>>,
    user: &'a User,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = laravel::Result<Value>> + Send + 'a>> {
    // De quy async phai box (Rust khong cho `async fn` de quy truc tiep).
    Box::pin(async move {
        let perms = folder.folder_permission(user).await?;
        let mut value = serialize::folder_json_raw(folder, &perms);
        let mut children = Vec::new();
        for child in by_parent.get(&Some(folder.id)).cloned().unwrap_or_default() {
            children.push(home_node(child, by_parent, user).await?);
        }
        value["childrens"] = json!(children);
        Ok(value)
    })
}

/// POST /api/v1/admin/list-folder-of-user — folder duoc chia se thang cho mot user (thu muc con ke
/// thua nen khong liet ke), sort theo
/// `model_role_created_at` roi theo chuoi role (giong `usort` goc).
pub async fn list_folders_of_user(Authenticated(_admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(user_id) = validate::as_u64(&body, "user_id") else {
        return Ok(respond::bad_request(messages::required("user_id")));
    };
    let Some(target) = User::find(user_id).await? else {
        return Ok(respond::bad_request(messages::not_found("Người dùng")));
    };
    if target.has_role("admin").await? {
        return Ok(Json(json!({
            "success": true,
            "message": "Admin có quyền tất cả thư mục.",
        }))
        .into_response());
    }

    let mut folders_json: Vec<(Option<laravel::time::Timestamp>, String, Value)> = Vec::new();
    for (folder_id, relation, created_at) in access_grants::direct_folder_grants(user_id).await? {
        let Some(folder) = Folder::find_alive(folder_id).await? else {
            continue;
        };
        let perms = folder.folder_permission(&target).await?;
        let mut value = serialize::folder_json(&folder, &perms);
        value["role"] = json!(relation.as_str());
        value["model_role_created_at"] = match &created_at {
            Some(ts) => json!(ts),
            None => Value::Null,
        };
        value["breadcrumb"] = json!(folder.display_breadcrumb().await?);
        value["parent"] = json!({ "id": folder.folder_id });
        folders_json.push((created_at, relation.as_str().to_string(), value));
    }
    // Sort giong goc: theo created_at, roi theo chuoi role (alphabet:
    // admin < editor < viewer).
    folders_json.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let items: Vec<Value> = folders_json.into_iter().map(|(_, _, v)| v).collect();
    Ok(respond::ok(json!({ "folders": items })))
}
