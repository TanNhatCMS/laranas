use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{dashboard, files, pages};
use crate::http::middleware::ForceJsonAccept;
use crate::routes::{api, areas};

pub fn routes(route: &mut Router) {
    // API dang ky trong nhom `web` (co session) — xem ghi chu o api.rs.
    // `ForceJsonAccept` gan o nhom ngoai de chay TRUOC `Authenticate::via`
    // (nhom trong, api.rs): thieu `Accept` JSON thi 401 van render JSON
    // thay vi redirect 302 ve `/login` (ke-hoach-body-accept §3).
    route.prefix("/api/v1").middleware(ForceJsonAccept).group(|route| {
        api::routes(route);
    });

    // Link xem file co chu ky (co the dung khi chua dang nhap — chu ky
    // duoc kiem tra trong handler).
    route.get("/view/{path}", files::view_file);
    route.get("/view/file/{id}", files::view_file_by_id);

    // Trang yeu cau tep: cong khai, khong can dang nhap (token trong URL).
    route.get("/file-request/{token}", pages::file_request);
    // Link chia se: cong khai, du lieu qua `POST /api/v1/share/*` bang token.
    route.get("/s/{token}", pages::share);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", pages::show_login);
    });
    areas::mount_public(route);
    areas::mount_pages(route);
    route.get("/admin/disks", pages::admin_disks).middleware(Authenticate);
    route
        .get("/admin/audit-log", pages::admin_audit_log)
        .middleware(Authenticate);
    route
        .get("/admin/shared-drives", pages::admin_shared_drives)
        .middleware(Authenticate);
    route
        .get("/admin/maintenance", pages::admin_maintenance)
        .middleware(Authenticate);
    route
        .get("/admin/redirect-rules", pages::admin_redirect_rules)
        .middleware(Authenticate);
    route.get("/admin/roles", pages::admin_roles).middleware(Authenticate);
    route
        .get("/admin/permissions", pages::admin_permissions)
        .middleware(Authenticate);
    route.get("/", pages::home).middleware(Authenticate);
    route.get("/dashboard", dashboard::redirect).middleware(Authenticate);
    route.get("/my-drive", pages::my_drive).middleware(Authenticate);
    route.get("/starred", pages::starred).middleware(Authenticate);
    route.get("/recent", pages::recent).middleware(Authenticate);
    route
        .get("/shared-with-me", pages::shared_with_me)
        .middleware(Authenticate);

    // Catch-all nhu Angular `/**` -> ve `/`. LaraNAS khong dang ky nhom `.api(..)`
    // nen fallback web nay nhan ca GET/HEAD duoi `/api`: tra JSON 404 cho cac
    // URI do thay vi redirect. Request khac GET/HEAD khong chay fallback.
    route.fallback(async |request: Request| -> Response {
        let path = request.path();
        if path == "/api" || path.starts_with("/api/") {
            return Json(serde_json::json!({ "message": "Not Found" })).with_status(404);
        }
        laravel::http::Redirect::to("/").into_response()
    });
}

/// Phần trình duyệt của Login Flow v2 — trang đồng ý của client Nextcloud; cần session và
/// CSRF nên ở nhóm `web`. Đăng ký cùng điều kiện với `routes::nextcloud::routes` (`src/app.rs`).
pub fn nextcloud_routes(route: &mut Router) {
    use crate::http::handlers::nextcloud::login_flow;

    route.get("/index.php/login/v2/flow/{token}", login_flow::landing);
    route.post("/index.php/login/v2/grant", login_flow::grant);
    route.post("/index.php/login/v2/decline", login_flow::decline);
}
