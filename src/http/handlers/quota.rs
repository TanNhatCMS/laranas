use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::{messages, quota::QuotaService, system_permissions};

/// POST /api/v1/storage/usage — used bytes, quota bytes, file count cua user
/// dang dang nhap (Req 8.2).
pub async fn usage(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    let usage = QuotaService::usage(user.id).await?;
    Ok(respond::ok(json!({
        "used_bytes": usage.used_bytes,
        "quota_bytes": usage.quota_bytes,
        "file_count": usage.file_count,
    })))
}

/// POST /api/v1/admin/quota/show — `{user_id}`; dung luong da dung va han muc cua mot user,
/// de admin xem truoc khi dat lai.
pub async fn show(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(user_id) = validate::as_u64(&body, "user_id") else {
        return Ok(respond::bad_request(messages::required("user_id")));
    };
    if User::find(user_id).await?.is_none() {
        return Ok(respond::not_found(messages::not_found("Người dùng")));
    }
    let usage = QuotaService::usage(user_id).await?;
    Ok(respond::ok(json!({
        "user_id": user_id,
        "used_bytes": usage.used_bytes,
        "quota_bytes": usage.quota_bytes,
        "file_count": usage.file_count,
    })))
}

/// POST /api/v1/admin/quota/set — `{user_id, quota_bytes}`; can quyen
/// `users.manage` (kiem tra o `require_admin`); tai khoan co vai tro he thong thi chi admin.
pub async fn set_quota(Authenticated(actor): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(user_id) = validate::as_u64(&body, "user_id") else {
        return Ok(respond::bad_request(messages::required("user_id")));
    };
    let Some(quota_bytes) = validate::as_i64(&body, "quota_bytes") else {
        return Ok(respond::bad_request(messages::required("quota_bytes")));
    };
    if quota_bytes < 0 {
        return Ok(respond::bad_request(messages::in_list("quota_bytes")));
    }
    if User::find(user_id).await?.is_none() {
        return Ok(respond::not_found(messages::not_found("Người dùng")));
    }
    if !system_permissions::may_manage_account(actor.id, user_id).await? {
        return Ok(respond::forbidden(messages::protected_account()));
    }
    QuotaService::set_quota(user_id, quota_bytes).await?;
    let usage = QuotaService::usage(user_id).await?;
    Ok(respond::ok(json!({
        "user_id": user_id,
        "used_bytes": usage.used_bytes,
        "quota_bytes": usage.quota_bytes,
        "file_count": usage.file_count,
    })))
}

/// POST /api/v1/admin/quota/recalculate — `{user_id?}`; khong co `user_id` thi
/// tinh lai cho moi user (Req 8.5).
pub async fn recalculate(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let user_id = validate::as_u64(&body, "user_id");
    if let Some(id) = user_id
        && User::find(id).await?.is_none()
    {
        return Ok(respond::not_found(messages::not_found("Người dùng")));
    }
    let results = QuotaService::recalculate(user_id).await?;
    let users: Vec<_> = results
        .iter()
        .map(|(id, used)| json!({ "user_id": id, "used_bytes": used }))
        .collect();
    Ok(respond::ok(json!({ "users": users })))
}
