use laravel::prelude::*;
use std::future::Future;

use crate::http::{respond, validate};
use crate::models::{File, Folder, User};
use crate::services::changes::Changes;
use crate::services::messages;

/// Tang `files.version` truoc khi sua file; `base` lech -> 409
/// (`respond::version_conflict`). Tra version moi.
pub async fn claim_file(file_id: u64, base: Option<i64>) -> laravel::Result<Result<i64, Response>> {
    Ok(Changes::claim_file(file_id, base)
        .await?
        .map_err(|conflict| respond::version_conflict(conflict.current_version)))
}

/// `base_version` tuy chon trong body cua thao tac sua file.
pub fn base_version(body: &serde_json::Value) -> Option<i64> {
    validate::as_i64(body, "base_version")
}

/// Port `BaseAPIController::checkPermissionFolder` (goc):
/// admin toan cuc pass; folder khong ton tai -> 404; folder admin pass;
/// nguoc lai can quan he (cap thang hoac ke thua) co quyen do; thieu -> 403.
/// Tra `Some(response-loi)` khi phai dung lai, `None` khi duoc phep.
pub async fn check_folder_permission(
    user: &User,
    folder_id: u64,
    permission: &str,
    allow_trash: bool,
) -> laravel::Result<Option<Response>> {
    if user.has_role("admin").await? {
        return Ok(None);
    }
    let folder = if allow_trash {
        Folder::find_with_trashed(folder_id).await?
    } else {
        Folder::find_alive(folder_id).await?
    };
    let Some(folder) = folder else {
        return Ok(Some(respond::not_found(messages::not_found("Thư mục"))));
    };
    if folder.has_permission(user, permission).await? {
        return Ok(None);
    }
    Ok(Some(respond::forbidden(messages::permission_denied())))
}

/// Nhu `check_folder_permission` nhung cho mot file: tinh ca quan he cap thang tren file. Tao, xoa va
/// di chuyen la quyen tren thu muc chua file, khong dung ham nay.
pub async fn check_file_permission(user: &User, file: &File, permission: &str) -> laravel::Result<Option<Response>> {
    if user.has_role("admin").await? {
        return Ok(None);
    }
    if Folder::find_alive(file.folder_id).await?.is_none() {
        return Ok(Some(respond::not_found(messages::not_found("Thư mục"))));
    }
    if file.has_permission(user, permission).await? {
        return Ok(None);
    }
    Ok(Some(respond::forbidden(messages::permission_denied())))
}

/// Lay `id` bat buoc tu body; thieu -> `None` (call-site tra 400).
pub fn required_id(body: &serde_json::Value) -> Option<u64> {
    validate::as_u64(body, "id")
}

/// Chạy `work` trên một task riêng, cho các service có future lớn: lồng trong request,
/// future đó làm tràn stack 2 MiB của test thread (queue chạy sync). `work` là closure để
/// future chỉ được tạo bên trong task, không phải trên stack của handler.
pub async fn on_own_task<T, E, F, Fut>(work: F) -> laravel::Result<Result<T, E>>
where
    T: Send + 'static,
    E: Send + 'static,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = Result<T, E>> + Send + 'static,
{
    laravel::task::spawn(async move { work().await })
        .await
        .map_err(|err| laravel::Error::msg(format!("tác vụ trên task riêng bị panic: {err}")))
}
