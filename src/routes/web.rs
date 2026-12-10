use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{files, pages};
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

    // Trang yeu cau tep: cong khai, khong can dang nhap (token trong URL).
    route.get("/file-request/{token}", pages::file_request);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", pages::show_login);
    });
    areas::mount_public(route);
    areas::mount_pages(route);
    route.get("/register", pages::show_register).middleware(Authenticate);
    route.get("/user-manager", pages::user_manager).middleware(Authenticate);
    route.get("/admin/disks", pages::admin_disks).middleware(Authenticate);
    route.get("/", pages::home).middleware(Authenticate);
    route.get("/starred", pages::starred).middleware(Authenticate);
    route.get("/recent", pages::recent).middleware(Authenticate);
    route
        .get("/shared-with-me", pages::shared_with_me)
        .middleware(Authenticate);

    // Catch-all nhu Angular `/**` -> ve `/`, nhung rieng /api/* (ca tien to
    // cu da chet lan /api/v1/*) tra 404 JSON de client khong nhan nham redirect.
    route.fallback(async |request: Request| {
        if request.path().starts_with("/api/") {
            Err(laravel::abort(404))
        } else {
            Ok(laravel::http::Redirect::to("/").into_response())
        }
    });
}
