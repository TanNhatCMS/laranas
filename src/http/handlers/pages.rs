use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use laravel::time::Timestamp;

use crate::http::handlers::nextcloud;
use crate::models::{Folder, User};
use crate::services::file_requests::{FileRequestService, is_expired};
use crate::services::system_permissions::{self as sys, SystemAccess};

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

/// GET /s/{token} — trang link chia se cong khai (khong dang nhap). Chi tra token; trang tu goi
/// `POST /api/v1/share/access` nen link sai/het han khong lo gi khac voi link dung.
pub async fn share(Params(token): Params<String>) -> Page {
    inertia::render("Share", props! { token })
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

/// GET /login — form dang nhap (chi khach). `?redirect=` chi nhan link cua luong dang nhap
/// client Nextcloud; dang nhap xong thi quay lai do (xem `nextcloud::login_flow`).
#[laravel::auth::page(login)]
pub async fn show_login(request: Request) -> Page {
    inertia::render(
        "Login",
        props! { redirect => nextcloud::login_flow::redirect_target(&request) },
    )
}

/// Trang quan tri: admin, hoac nguoi co mot trong cac quyen `any_of`; nguoi khac ve `/`.
async fn admin_page(request: Request, component: &str, any_of: &[&str]) -> laravel::Result<Response> {
    let user: Option<User> = request.user().await?;
    if let Some(user) = user
        && SystemAccess::of(user.id).await?.allows_any(any_of)
    {
        return Ok(inertia::render(component, props! {}).into_response());
    }
    Ok(laravel::http::Redirect::to("/").into_response())
}

/// GET /admin/disks — o dia; nguoi co `disks.view` chi xem, quan ly thuoc admin.
pub async fn admin_disks(request: Request) -> laravel::Result<Response> {
    admin_page(request, "AdminDisks", &[sys::DISKS_VIEW]).await
}

/// GET /admin/audit-log — nhat ky kiem toan toan he thong.
pub async fn admin_audit_log(request: Request) -> laravel::Result<Response> {
    admin_page(request, "admin/AuditLog", &[sys::AUDIT_VIEW]).await
}

/// GET /admin/shared-drives — drive dung chung: tao, thanh vien, han muc.
pub async fn admin_shared_drives(request: Request) -> laravel::Result<Response> {
    admin_page(request, "admin/SharedDrives", &[sys::DRIVES_VIEW]).await
}

/// GET /admin/maintenance — chay tay va lich su tac vu bao tri chunk.
pub async fn admin_maintenance(request: Request) -> laravel::Result<Response> {
    admin_page(request, "admin/Maintenance", &[sys::MAINTENANCE_VIEW]).await
}

/// GET /admin/redirect-rules — quy tac chuyen huong URL cu.
pub async fn admin_redirect_rules(request: Request) -> laravel::Result<Response> {
    admin_page(request, "admin/RedirectRules", &[sys::REDIRECTS_VIEW]).await
}

/// GET /admin/roles — vai tro he thong va tuy chinh (chi admin).
pub async fn admin_roles(request: Request) -> laravel::Result<Response> {
    admin_page(request, "admin/Roles", &[]).await
}

/// GET /admin/permissions — danh muc quyen he thong (chi admin).
pub async fn admin_permissions(request: Request) -> laravel::Result<Response> {
    admin_page(request, "admin/Permissions", &[]).await
}
