use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::http::respond;
use crate::services::messages;
use crate::services::system_permissions::{self as sys, SystemAccess};

const PREFIX: &str = "/api/v1/admin";

/// Quyền hệ thống mở được từng API quản trị (có một trong các quyền là đủ). Mặc định đóng: đường
/// dẫn không có ở đây thì chỉ admin gọi được.
fn permissions_for(path: &str) -> &'static [&'static str] {
    let Some(path) = path.strip_prefix(PREFIX) else {
        return &[];
    };
    match path {
        // Danh sách chọn người ở trang người dùng, thành viên drive và bộ lọc nhật ký.
        "/list-user" => &[sys::USERS_VIEW, sys::DRIVES_MANAGE, sys::AUDIT_VIEW],
        "/users" | "/list-folder-of-user" | "/quota/show" => &[sys::USERS_VIEW],
        "/edit-user" | "/delete-user" | "/users/lock" | "/quota/set" | "/quota/recalculate" => &[sys::USERS_MANAGE],
        "/shared-drives/list" | "/shared-drives/members" => &[sys::DRIVES_VIEW],
        "/shared-drives/create"
        | "/shared-drives/add-member"
        | "/shared-drives/change-role"
        | "/shared-drives/remove-member"
        | "/shared-drives/quota/set" => &[sys::DRIVES_MANAGE],
        "/disks" | "/disks/usage" => &[sys::DISKS_VIEW],
        "/audit-log" => &[sys::AUDIT_VIEW],
        "/login-attempts" => &[sys::LOGINS_VIEW],
        "/maintenance/runs" => &[sys::MAINTENANCE_VIEW],
        "/maintenance/runs/create" => &[sys::MAINTENANCE_RUN],
        "/redirect-rules" => &[sys::REDIRECTS_VIEW],
        "/redirect-rules/create" | "/redirect-rules/update" | "/redirect-rules/delete" => &[sys::REDIRECTS_MANAGE],
        _ => &[],
    }
}

/// Khu quản trị: admin qua hết; người khác chỉ qua API mà quyền hệ thống của họ mở. Trả 403 envelope
/// `{success:false, message: permission_denied}` thay vì 403 mặc định của framework.
#[middleware]
pub async fn require_admin(request: Request, next: Next) -> Response {
    let authorized = match request.user().await {
        Ok(Some(user)) => {
            let user: crate::models::User = user;
            match SystemAccess::of(user.id).await {
                Ok(access) => access.allows_any(permissions_for(request.uri().path())),
                Err(_) => false,
            }
        }
        _ => false,
    };
    if !authorized {
        return respond::forbidden(messages::permission_denied()).into_response();
    }
    next.run(request).await
}
