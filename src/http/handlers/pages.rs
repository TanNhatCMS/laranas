use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::User;

/// GET / — trang chinh (Home + MainList). Chi user da dang nhap
/// (middleware `Authenticate` o route).
#[laravel::auth::page(home)]
pub async fn home(Authenticated(_user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render("Home", props! {}))
}

/// GET /starred — muc da gan sao (du lieu qua POST /api/v1/starred).
pub async fn starred(Authenticated(_user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render("Starred", props! {}))
}

/// GET /recent — muc cap nhat gan day (POST /api/v1/recent).
pub async fn recent(Authenticated(_user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render("Recent", props! {}))
}

/// GET /shared-with-me — muc nguoi khac chia se (POST /api/v1/shared-with-me).
pub async fn shared_with_me(Authenticated(_user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render("SharedWithMe", props! {}))
}

/// GET /login — form dang nhap (chi khach).
#[laravel::auth::page(login)]
pub async fn show_login() -> Page {
    inertia::render("Login", props! {})
}

/// GET /register — form tao user (chi admin thay link; server chan
/// non-admin o API register).
pub async fn show_register() -> Page {
    inertia::render("Register", props! {})
}

/// GET /user-manager — quan ly user (chi admin; non-admin ve `/`).
pub async fn user_manager(request: Request) -> laravel::Result<Response> {
    let user: Option<User> = request.user().await?;
    match user {
        Some(user) if user.has_role("admin").await.unwrap_or(false) => {
            Ok(inertia::render("UserManager", props! {}).into_response())
        }
        _ => Ok(laravel::http::Redirect::to("/").into_response()),
    }
}
