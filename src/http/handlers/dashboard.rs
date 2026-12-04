//! Dashboard admin (Req 13.5, 13.6).
use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::respond;
use crate::models::User;
use crate::services::dashboard::DashboardService;
use crate::services::{messages, permissions};

/// POST /api/v1/admin/dashboard — chi admin (403 voi nguoi khac).
/// 200: `{success, data:{total_users, total_files, total_folders,
/// total_used_bytes, disk_total_bytes, disk_free_bytes, disk_used_percent,
/// status: "ok"|"warning"|"error"}}`; cac truong `disk_*` la `null` khi khong
/// doc duoc o dia (khi do `status` = `error`).
pub async fn show(Authenticated(user): Authenticated<User>) -> respond::ApiResult {
    // Nhom `/admin` da co `require_admin`; kiem tra lai de handler khong phu
    // thuoc cach dang ky route.
    if !permissions::has_role(user.id, "admin").await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let dashboard = DashboardService::collect().await?;
    Ok(respond::ok(dashboard.to_json()))
}
