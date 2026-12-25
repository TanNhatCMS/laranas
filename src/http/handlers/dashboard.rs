//! Dashboard admin (Req 13.5, 13.6).
use laravel::auth::Authenticated;
use laravel::http::Redirect;
use laravel::inertia::{self, props};
use laravel::prelude::*;

use crate::http::{respond, validate};
use crate::models::User;
use crate::services::dashboard::{DashboardService, RoleDashboard};
use crate::services::role_policy::{GlobalRole, RolePolicy};
use crate::services::team_scope::TeamScope;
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

/// GET /dashboard — chuyen toi trang tong quan dung vai tro.
pub async fn redirect(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let target = match RolePolicy::role_of(user.id).await? {
        GlobalRole::Admin => "/admin/dashboard",
        GlobalRole::Manager => "/manager/dashboard",
        GlobalRole::Member => "/member/dashboard",
    };
    Ok(Redirect::to(target).into_response())
}

/// POST /api/v1/dashboard — `view` chon dashboard member, manager hoac admin; bo trong giu API cu.
/// Vai tro lay tu DB; client khong the xin dashboard cao hon vai tro cua minh.
pub async fn widgets(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let role = RolePolicy::role_of(user.id).await?;
    let body = validate::body(&request).await;
    let view = match body.get("view") {
        None => None,
        Some(value) => match value.as_str().and_then(GlobalRole::parse) {
            Some(view) => Some(view),
            None => return Ok(respond::bad_request("Dashboard không hợp lệ.")),
        },
    };
    if matches!(
        (role, view),
        (GlobalRole::Member, Some(GlobalRole::Manager | GlobalRole::Admin))
            | (GlobalRole::Manager, Some(GlobalRole::Admin))
    ) {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    Ok(respond::ok(RoleDashboard::widgets_for_view(&user, role, view).await))
}

/// Trang dashboard chi render khung; du lieu tai qua `POST /api/v1/dashboard`.
fn page(component: &'static str) -> Response {
    inertia::render(component, props! {}).into_response()
}

/// GET /member/dashboard — moi user da dang nhap.
pub async fn member_page(Authenticated(_user): Authenticated<User>) -> laravel::Result<Response> {
    Ok(page("member/Dashboard"))
}

/// GET /manager/dashboard — manager hoac admin, nguoi khac ve `/`.
pub async fn manager_page(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let role = RolePolicy::role_of(user.id).await?;
    if role == GlobalRole::Member {
        return Ok(Redirect::to("/").into_response());
    }
    let no_team = TeamScope::for_role(user.id, role).await?.is_empty();
    Ok(inertia::render("manager/Dashboard", props! { no_team }).into_response())
}

/// GET /admin/dashboard — chi admin, nguoi khac ve `/`.
pub async fn admin_page(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    if RolePolicy::role_of(user.id).await? != GlobalRole::Admin {
        return Ok(Redirect::to("/").into_response());
    }
    Ok(page("admin/Dashboard"))
}
