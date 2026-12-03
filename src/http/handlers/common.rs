use laravel::prelude::*;

use crate::http::{respond, validate};
use crate::models::{Folder, User};
use crate::services::messages;

/// Port `BaseAPIController::checkPermissionFolder` (goc):
/// admin toan cuc pass; folder khong ton tai -> 404; folder admin pass;
/// nguoc lai check permission `Folder.{id}.{perm}`; thieu -> 403.
/// Tra `Some(response-loi)` khi phai dung lai, `None` khi duoc phep.
pub async fn check_folder_permission(
    user: &User,
    folder_id: i64,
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
    if folder.has_role(user, "admin").await? {
        return Ok(None);
    }
    if folder.has_permission(user, permission).await? {
        return Ok(None);
    }
    Ok(Some(respond::forbidden(messages::permission_denied())))
}

/// Lay `id` bat buoc tu body; thieu -> `None` (call-site tra 400).
pub fn required_id(body: &serde_json::Value) -> Option<i64> {
    validate::as_i64(body, "id")
}
