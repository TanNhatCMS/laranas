use laravel::auth::Authenticated;
use laravel::db::{self, Driver};
use laravel::prelude::*;
use serde_json::json;

use crate::http::{respond, serialize, validate};
use crate::models::User;
use crate::services::activity_log::{ACTION_ROLE_CHANGED, ActivityLogService, SUBJECT_TYPE_USER};
use crate::services::role_policy::{GlobalRole, RolePolicy};
use crate::services::{messages, permissions};

/// POST /api/v1/admin/users/set-role — chi admin; body `{user_id, role}`.
pub async fn update(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    if !admin.has_role("admin").await? {
        return Ok(respond::forbidden(messages::permission_denied()));
    }
    let body = validate::body(&request).await;
    let Some(user_id) = validate::as_u64(&body, "user_id") else {
        return Ok(respond::bad_request(messages::required("ID")));
    };
    let Some(new_role) = validate::as_str(&body, "role").and_then(GlobalRole::parse) else {
        return Ok(respond::bad_request(messages::invalid_role()));
    };
    let Some(target) = User::find(user_id).await? else {
        return Ok(respond::bad_request(messages::not_found("Người dùng")));
    };

    let changed = db::transaction(async |tx| {
        // Khoa advisory tuan tu hoa doi vai tro, chong race last-admin.
        if tx.driver() == Driver::Postgres {
            db::query!("SELECT pg_advisory_xact_lock(5494490482400085325)")
                .select()
                .await?;
        }
        let old = RolePolicy::role_of(user_id).await?;
        if old == GlobalRole::Admin
            && new_role != GlobalRole::Admin
            && permissions::count_users_with_role("admin").await?.saturating_sub(1) == 0
        {
            return Ok(None);
        }
        match new_role {
            GlobalRole::Member => {
                permissions::remove_role(user_id, "admin").await?;
                permissions::remove_role(user_id, "manager").await?;
            }
            GlobalRole::Manager => {
                permissions::ensure_role("manager").await?;
                permissions::assign_role(user_id, "manager").await?;
                permissions::remove_role(user_id, "admin").await?;
            }
            GlobalRole::Admin => {
                permissions::ensure_role("admin").await?;
                permissions::assign_role(user_id, "admin").await?;
                permissions::remove_role(user_id, "manager").await?;
            }
        }
        Ok(Some(old))
    })
    .await?;

    let Some(old) = changed else {
        return Ok(respond::bad_request(messages::last_admin()));
    };

    ActivityLogService::record_subject(
        Some(admin.id),
        ACTION_ROLE_CHANGED,
        SUBJECT_TYPE_USER,
        user_id,
        Some(json!({ "old": old.as_str(), "new": new_role.as_str() })),
    )
    .await;

    Ok(respond::ok_msg(
        messages::updated("Vai trò"),
        json!({ "user": serialize::user_json(&target), "role": new_role }),
    ))
}
