use laravel::auth::Authenticated;
use laravel::db::{self, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

use crate::http::{respond, serialize, validate};
use crate::models::User;
use crate::services::activity_log::{ACTION_USER_LOCKED, ACTION_USER_UNLOCKED, ActivityLogService, SUBJECT_TYPE_USER};
use crate::services::{jwt, messages};

/// POST /api/v1/admin/users/lock — chi admin; body `{user_id, locked}`.
///
/// Khoa: ghi `users.disabled_at`, thu hoi moi refresh token va xoa session cua user. Access
/// token con han bi `JwtAuth` tu choi vi guard doc lai user. Mo khoa: xoa `disabled_at`; user
/// dang nhap lai binh thuong. Goi lai voi cung trang thai thi khong doi gi.
pub async fn update(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !admin.has_role("admin").await? {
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

    if target.is_disabled() != locked {
        let now: Timestamp = laravel::now().into();
        let disabled_at: Option<Timestamp> = locked.then_some(now);
        db::transaction(async |_tx| {
            db::table("users")
                .filter(col("id").eq(user_id))
                .update(values! { disabled_at: disabled_at, updated_at: now })
                .await?;
            if locked {
                jwt::revoke_all_user_refresh_tokens(user_id).await?;
                db::table("sessions")
                    .filter(col("user_id").eq(user_id))
                    .delete()
                    .await?;
            }
            Ok(())
        })
        .await?;
        ActivityLogService::record_subject(
            Some(admin.id),
            if locked {
                ACTION_USER_LOCKED
            } else {
                ACTION_USER_UNLOCKED
            },
            SUBJECT_TYPE_USER,
            user_id,
            None,
        )
        .await;
    }

    let Some(user) = User::find(user_id).await? else {
        return Ok(respond::not_found(messages::not_found("Người dùng")));
    };
    let message = if locked {
        "Đã khóa tài khoản."
    } else {
        "Đã mở khóa tài khoản."
    };
    let mut value = serialize::user_json(&user);
    value["disabled_at"] = json!(user.disabled_at);
    Ok(respond::ok_msg(message, json!({ "user": value })))
}
