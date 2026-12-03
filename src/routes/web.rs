use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{files, pages};
use crate::routes::api;

pub fn routes(route: &mut Router) {
    // API dang ky trong nhom `web` (co session) — xem ghi chu o api.rs.
    route.prefix("/api").group(|route| {
        api::routes(route);
    });

    // Link xem file co chu ky (co the dung khi chua dang nhap — chu ky
    // duoc kiem tra trong handler).
    route.get("/view/{path}", files::view_file);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", pages::show_login);
    });
    route.get("/register", pages::show_register).middleware(Authenticate);
    route.get("/user-manager", pages::user_manager).middleware(Authenticate);
    route.get("/", pages::home).middleware(Authenticate);

    // Catch-all nhu Angular `/**` -> ve `/`, nhung rieng /api/* tra 404
    // JSON de client khong nhan nham redirect.
    route.fallback(async |request: Request| {
        if request.path().starts_with("/api/") {
            Err(laravel::abort(404))
        } else {
            Ok(laravel::http::Redirect::to("/").into_response())
        }
    });
}
