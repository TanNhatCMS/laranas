use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use laravel::time::Timestamp;

use crate::models::{Folder, User};
use crate::services::file_requests::{FileRequestService, is_expired};

/// GET / — trang chu kieu Drive (thu muc va tep de xuat). Chi user da dang nhap
/// (middleware `Authenticate` o route).
#[laravel::auth::page(home)]
pub async fn home(Authenticated(_user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render("Home", props! {}))
}

/// GET /my-drive — trinh duyet thu muc (Drive cua toi). `?folder=`, `?view=trash`
/// va `?new=` do client doc.
pub async fn my_drive(Authenticated(_user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render("MyDrive", props! {}))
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

/// GET /file-request/{token} — trang tai len cong khai (khong dang nhap).
/// Chi tra ten folder, trang thai link va token; khong liet ke noi dung
/// folder. Link khong hop le van render trang (`valid = false`) de khong
/// lo su ton tai cua folder.
pub async fn file_request(Params(token): Params<String>) -> laravel::Result<Page> {
    let link = FileRequestService::find_by_token(&token).await?;
    let folder = match &link {
        Some(link) => Folder::find_alive(link.folder_id).await?,
        None => None,
    };
    let valid = link.is_some() && folder.is_some();
    let now: Timestamp = laravel::now().into();
    let expired = link.as_ref().is_some_and(|l| is_expired(l.expires_at, now));
    let folder_name = folder.map(|f| f.name).unwrap_or_default();
    Ok(inertia::render(
        "FileRequest",
        props! { token, valid, expired, folder_name },
    ))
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

/// GET /admin/disks — quan ly o dia (chi admin; non-admin ve `/`).
pub async fn admin_disks(request: Request) -> laravel::Result<Response> {
    let user: Option<User> = request.user().await?;
    match user {
        Some(user) if user.has_role("admin").await.unwrap_or(false) => {
            Ok(inertia::render("AdminDisks", props! {}).into_response())
        }
        _ => Ok(laravel::http::Redirect::to("/").into_response()),
    }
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
