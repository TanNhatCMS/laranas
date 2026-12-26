//! Tai khoan cua thanh vien trong nhom (docs/ke-hoach-nhom-quan-ly.md, muc 5.4).
use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::common::on_own_task;
use crate::http::handlers::shared_drives::record_member_change;
use crate::http::handlers::team_drives::{grantable_role, scoped_drive};
use crate::http::{respond, serialize, validate};
use crate::models::User;
use crate::services::accounts::AccountService;
use crate::services::activity_log::{
    ACTION_ACCOUNT_CREATED, ACTION_ACCOUNT_UPDATED, ACTION_DRIVE_MEMBER_ADDED, ActivityLogService, SUBJECT_TYPE_USER,
};
use crate::services::messages;
use crate::services::shared_drives::{DriveError, SharedDriveService};
use crate::services::team_scope::{AccountAccess, TeamScope};

/// POST /api/v1/manager/accounts/create — `{drive_id, name, username, password, role}`. Tai khoan moi
/// luon la `member` toan cuc va vao drive trong cung transaction.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let role = match grantable_role(&body) {
        Ok(role) => role,
        Err(response) => return Ok(response),
    };
    let drive = match scoped_drive(&user, &body).await? {
        Ok(drive) => drive,
        Err(response) => return Ok(response),
    };
    let Some(name) = validate::as_str(&body, "name") else {
        return Ok(respond::bad_request(messages::required("Họ và tên")));
    };
    let Some(username) = validate::as_str(&body, "username") else {
        return Ok(respond::bad_request(messages::required("Tài khoản")));
    };
    let Some(password) = validate::as_str(&body, "password") else {
        return Ok(respond::bad_request(messages::required("Mật khẩu")));
    };
    if let Err(message) = validate::check_name(name)
        .and_then(|()| validate::check_username(username))
        .and_then(|()| validate::check_password(password))
    {
        return Ok(respond::bad_request(message));
    }
    if User::query().filter(User::name.eq(name)).count().await? > 0 {
        return Ok(respond::bad_request(messages::unique("Họ và tên")));
    }
    if User::query().filter(User::username.eq(username)).count().await? > 0 {
        return Ok(respond::bad_request(messages::unique("Tài khoản")));
    }

    let drive_id = drive.id;
    let (name, username, password) = (name.to_string(), username.to_string(), password.to_string());
    let created = on_own_task(move || async move {
        db::transaction(async |_tx| {
            let account: User = create!(User {
                name: name.clone(),
                username: username.clone(),
                password: password.clone(),
            })
            .await?;
            SharedDriveService::add_member(drive_id, account.id, role)
                .await
                .map_err(|err| match err {
                    DriveError::Db(err) => err,
                    other => laravel::Error::msg(format!("add_member: {other:?}")),
                })?;
            Ok(account)
        })
        .await
    })
    .await??;

    ActivityLogService::record_subject(
        Some(user.id),
        ACTION_ACCOUNT_CREATED,
        SUBJECT_TYPE_USER,
        created.id,
        Some(json!({ "drive_id": drive_id })),
    )
    .await;
    record_member_change(&user, &drive, ACTION_DRIVE_MEMBER_ADDED, created.id, None, Some(role)).await;
    Ok(respond::ok_msg(
        "Đã tạo tài khoản.",
        json!({ "user": serialize::user_json(&created), "drive_id": drive_id, "role": role }),
    ))
}

/// POST /api/v1/manager/accounts/update — `{user_id, name?, password?}`. Doi mat khau thi dang xuat
/// tai khoan khoi moi noi.
pub async fn update(Authenticated(user): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let mut target = match managed_account(&user, &body).await? {
        Ok(target) => target,
        Err(response) => return Ok(response),
    };
    for (field, label) in [("name", "Họ và tên"), ("password", "Mật khẩu")] {
        if body.get(field).is_some_and(|value| !value.is_string()) {
            return Ok(respond::bad_request(messages::regex(label)));
        }
    }
    let name = validate::as_str(&body, "name").map(str::to_string);
    let password = validate::as_str(&body, "password").map(str::to_string);
    if name.is_none() && password.is_none() {
        return Ok(respond::bad_request(messages::required("Họ và tên")));
    }
    if let Some(name) = &name {
        if let Err(message) = validate::check_name(name) {
            return Ok(respond::bad_request(message));
        }
        let taken = User::query()
            .filter(User::name.eq(name.as_str()) & User::id.ne(target.id))
            .count()
            .await?;
        if taken > 0 {
            return Ok(respond::bad_request(messages::unique("Họ và tên")));
        }
    }
    if let Some(password) = &password
        && let Err(message) = validate::check_password(password)
    {
        return Ok(respond::bad_request(message));
    }

    let mut properties = json!({});
    if let Some(name) = name.as_ref().filter(|name| **name != target.name) {
        properties["name"] = json!({ "old": target.name, "new": name });
    }
    if password.is_some() {
        properties["password_reset"] = json!(true);
    }
    let changed = properties != json!({});
    db::transaction(async |_tx| {
        if let Some(name) = name.clone() {
            laravel::model::update!(target { name: name }).await?;
        }
        if let Some(password) = password.clone() {
            laravel::model::update!(target { password: password }).await?;
            AccountService::end_sessions(target.id).await?;
        }
        Ok(())
    })
    .await?;
    if changed {
        ActivityLogService::record_subject(
            Some(user.id),
            ACTION_ACCOUNT_UPDATED,
            SUBJECT_TYPE_USER,
            target.id,
            Some(properties),
        )
        .await;
    }
    Ok(respond::ok_msg(
        messages::updated("Tài khoản"),
        json!({ "user": serialize::user_json(&target) }),
    ))
}

/// Tai khoan `user_id` cua body neu nguoi goi duoc quan ly: ngoai nhom -> 404, duoc bao ve -> 403.
pub(crate) async fn managed_account(user: &User, body: &Value) -> laravel::Result<Result<User, Response>> {
    let Some(user_id) = validate::as_u64(body, "user_id") else {
        return Ok(Err(respond::bad_request(messages::required("user_id"))));
    };
    let access = TeamScope::for_user(user.id).await?.account_access(user_id).await?;
    Ok(match (access, User::find(user_id).await?) {
        (AccountAccess::Manageable, Some(target)) => Ok(target),
        (AccountAccess::Protected, Some(_)) => Err(respond::forbidden(messages::permission_denied())),
        _ => Err(respond::not_found(messages::not_found("Người dùng"))),
    })
}
