use std::collections::{BTreeMap, BTreeSet};

use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::http::handlers::admin_roles::{checked_permission_ids, is_protected_role, parse_u64_array};
use crate::http::{respond, validate};
use crate::models::User;
use crate::services::access_expirations::{self, Expirations};
use crate::services::activity_log::{ACTION_USER_ACCESS_CHANGED, ActivityLogService, SUBJECT_TYPE_USER};
use crate::services::permissions::UserAccessChange;
use crate::services::{messages, permissions, system_permissions};

/// Id vai trò tùy chỉnh và id quyền hệ thống gán thêm mà user đang có, bỏ phần đã hết hạn.
async fn current(user_id: u64, expirations: &Expirations) -> laravel::Result<(BTreeSet<u64>, BTreeSet<u64>)> {
    let now: Timestamp = laravel::now().into();
    let roles = permissions::custom_roles_of(&[user_id])
        .await?
        .remove(&user_id)
        .unwrap_or_default();
    let direct = permissions::direct_permissions(user_id).await?;
    Ok((
        roles.into_iter().map(|role| role.id).collect(),
        direct
            .into_iter()
            .filter(|permission| system_permissions::find(&permission.name).is_some())
            .map(|permission| permission.id)
            .filter(|id| expirations.permissions.get(id).is_none_or(|at| *at > now))
            .collect(),
    ))
}

/// Hạn của từng mục trong `kept`: từ `{"<id>": giây epoch | RFC 3339}` của body. Thiếu cả trường thì giữ
/// hạn đang có, để client chưa biết tới hạn không biến quyền tạm thời thành vĩnh viễn.
fn expirations_for(
    body: &Value,
    key: &str,
    kept: &BTreeSet<u64>,
    current: &BTreeMap<u64, Timestamp>,
) -> Result<BTreeMap<u64, Timestamp>, Response> {
    let Some(given) = body.get(key).filter(|value| !value.is_null()) else {
        return Ok(current
            .iter()
            .filter(|(id, _)| kept.contains(id))
            .map(|(id, at)| (*id, *at))
            .collect());
    };
    let Some(given) = given.as_object() else {
        return Err(respond::bad_request(messages::regex(key)));
    };
    let now: Timestamp = laravel::now().into();
    let mut out = BTreeMap::new();
    for (id, value) in given {
        let at = match value {
            Value::Null => continue,
            Value::Number(seconds) => seconds
                .as_i64()
                .and_then(|seconds| Timestamp::from_second(seconds).ok()),
            Value::String(text) => text.parse().ok(),
            _ => None,
        };
        let (Ok(id), Some(at)) = (id.parse::<u64>(), at) else {
            return Err(respond::bad_request(messages::regex(key)));
        };
        if !kept.contains(&id) {
            continue;
        }
        if at <= now {
            return Err(respond::bad_request("Thời điểm hết hạn phải ở tương lai.".to_string()));
        }
        out.insert(id, at);
    }
    Ok(out)
}

/// Vai trò, quyền và hạn, dạng đọc được, cho nhật ký.
async fn described(roles: &BTreeSet<u64>, direct: &BTreeSet<u64>, expirations: &Expirations) -> laravel::Result<Value> {
    let ids = |set: &BTreeSet<u64>| set.iter().copied().collect::<Vec<_>>();
    let mut value = permissions::access_names(&ids(roles), &ids(direct)).await?;
    let mut until = serde_json::Map::new();
    for (id, at) in &expirations.roles {
        if let Some(name) = permissions::find_role_name(*id).await? {
            until.insert(name, json!(at));
        }
    }
    for (id, at) in &expirations.permissions {
        if let Some(name) = permissions::find_permission_name(*id).await? {
            until.insert(name, json!(at));
        }
    }
    if !until.is_empty() {
        value["expires_at"] = Value::Object(until);
    }
    Ok(value)
}

/// POST /api/v1/admin/users/access — `{user_id}`; vai trò tùy chỉnh và quyền gán thêm của một người.
pub async fn show(request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(user_id) = validate::as_u64(&body, "user_id") else {
        return Ok(respond::bad_request(messages::required("user_id")));
    };
    if User::find(user_id).await?.is_none() {
        return Ok(respond::not_found(messages::not_found("Người dùng")));
    }
    let expirations = access_expirations::of(user_id).await?;
    let (role_ids, permission_ids) = current(user_id, &expirations).await?;
    let until = |all: BTreeMap<u64, Timestamp>, held: &BTreeSet<u64>| -> BTreeMap<u64, Timestamp> {
        all.into_iter().filter(|(id, _)| held.contains(id)).collect()
    };
    Ok(respond::ok(json!({
        "user_id": user_id,
        "role_expirations": until(expirations.roles, &role_ids),
        "permission_expirations": until(expirations.permissions, &permission_ids),
        "role_ids": role_ids,
        "permission_ids": permission_ids,
    })))
}

/// POST /api/v1/admin/users/access/update — `{user_id, role_ids, permission_ids, role_expirations?,
/// permission_expirations?}`; đặt lại vai trò tùy chỉnh, quyền gán thêm và hạn của chúng. Vai trò toàn cục (`users/set-role`) và vai trò thư mục giữ nguyên.
pub async fn update(Authenticated(admin): Authenticated<User>, request: Request) -> respond::ApiResult {
    let body = validate::body(&request).await;
    let Some(user_id) = validate::as_u64(&body, "user_id") else {
        return Ok(respond::bad_request(messages::required("user_id")));
    };
    // Thiếu trường không được hiểu là "gỡ hết".
    for key in ["role_ids", "permission_ids"] {
        if !body.get(key).is_some_and(|value| value.is_array()) {
            return Ok(respond::bad_request(messages::array(key)));
        }
    }
    let role_ids: BTreeSet<u64> = match parse_u64_array(&body, "role_ids") {
        Ok(ids) => ids.into_iter().collect(),
        Err(resp) => return Ok(resp),
    };
    let permission_ids = match parse_u64_array(&body, "permission_ids") {
        Ok(ids) => ids,
        Err(resp) => return Ok(resp),
    };
    if User::find(user_id).await?.is_none() {
        return Ok(respond::not_found(messages::not_found("Người dùng")));
    }
    for &id in &role_ids {
        match permissions::find_role_name(id).await? {
            None => return Ok(respond::bad_request(messages::not_found("Vai trò"))),
            Some(name) if is_protected_role(&name) => {
                return Ok(respond::bad_request(
                    "Chỉ gán được vai trò tùy chỉnh ở đây.".to_string(),
                ));
            }
            Some(_) => {}
        }
    }
    let permission_ids: BTreeSet<u64> = match checked_permission_ids(permission_ids).await? {
        Ok(ids) => ids.into_iter().collect(),
        Err(resp) => return Ok(resp),
    };

    // Gỡ hẳn phần đã hết hạn trước, để dưới đây không xóa mất hạn của một quyền còn nằm trong bảng.
    // `Box::pin` ở đây và ở giao dịch bên dưới: stack 2 MiB của bản debug không chứa đủ.
    Box::pin(access_expirations::expire_user(user_id)).await?;
    let old_expirations = access_expirations::of(user_id).await?;
    let (old_roles, old_permissions) = current(user_id, &old_expirations).await?;
    let expirations = Expirations {
        roles: match expirations_for(&body, "role_expirations", &role_ids, &old_expirations.roles) {
            Ok(roles) => roles,
            Err(resp) => return Ok(resp),
        },
        permissions: match expirations_for(
            &body,
            "permission_expirations",
            &permission_ids,
            &old_expirations.permissions,
        ) {
            Ok(permissions) => permissions,
            Err(resp) => return Ok(resp),
        },
    };
    let old = described(&old_roles, &old_permissions, &old_expirations).await?;
    let change = UserAccessChange {
        add_roles: role_ids.difference(&old_roles).copied().collect(),
        remove_roles: old_roles.difference(&role_ids).copied().collect(),
        add_permissions: permission_ids.difference(&old_permissions).copied().collect(),
        remove_permissions: old_permissions.difference(&permission_ids).copied().collect(),
    };
    db::transaction(async |_tx| {
        Box::pin(permissions::change_user_access(user_id, &change)).await?;
        Box::pin(access_expirations::replace(user_id, &expirations)).await
    })
    .await?;
    let new = described(&role_ids, &permission_ids, &expirations).await?;
    ActivityLogService::record_subject(
        Some(admin.id),
        ACTION_USER_ACCESS_CHANGED,
        SUBJECT_TYPE_USER,
        user_id,
        Some(json!({
            "added_role_ids": change.add_roles,
            "removed_role_ids": change.remove_roles,
            "added_permission_ids": change.add_permissions,
            "removed_permission_ids": change.remove_permissions,
            "old": old,
            "new": new,
        })),
    )
    .await;
    Ok(respond::ok_msg(
        messages::updated("Vai trò và quyền"),
        json!({ "user_id": user_id, "role_ids": role_ids, "permission_ids": permission_ids }),
    ))
}
