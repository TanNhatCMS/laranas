use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::http::{respond, serialize, validate};
use crate::models::User;
use crate::services::accounts::AccountService;
use crate::services::messages;
use crate::services::system_permissions::{self, USERS_MANAGE};

/// POST /api/v1/admin/users/lock — can quyen `users.manage`; body `{user_id, locked}`.
///
/// Khoa: ghi `users.disabled_at`, thu hoi moi refresh token va xoa session cua user. Access
/// token con han bi `JwtAuth` tu choi vi guard doc lai user. Mo khoa: xoa `disabled_at`; user
/// dang nhap lai binh thuong. Goi lai voi cung trang thai thi khong doi gi.
pub async fn update(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !system_permissions::allows(admin.id, USERS_MANAGE).await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let body = validate::body(&request).await;
    let Some(user_id) = validate::as_u64(&body, "user_id") else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(locked) = validate::as_bool(&body, "locked") else {
        return Ok(respond::bad_request(messages::required("locked")));
    };
    if locked && user_id == admin.id {
        return Ok(respond::bad_request(messages::cannot_lock_self()));
    }
    let Some(target) = User::find(user_id).await? else {
        return Ok(respond::not_found(messages::not_found("Người dùng")));
    };

    if !system_permissions::may_manage_account(admin.id, user_id).await? {
        return Ok(respond::forbidden(messages::protected_account()));
    }

    AccountService::set_locked(admin.id, &target, locked).await?;

    let Some(user) = User::find(user_id).await? else {
        return Ok(respond::not_found(messages::not_found("Người dùng")));
    };
    let mut value = serialize::user_json(&user);
    value["disabled_at"] = json!(user.disabled_at);
    Ok(respond::ok_msg(
        messages::account_lock_changed(locked),
        json!({ "user": value }),
    ))
}
