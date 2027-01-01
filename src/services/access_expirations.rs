//! Hạn của vai trò tùy chỉnh và quyền hệ thống gán cho một người (bảng `access_expirations`). Năm bảng
//! của spatie giữ nguyên: phần đã hết hạn bị bỏ qua ngay khi kiểm tra (`permissions::granted_among`),
//! rồi được gỡ hẳn mỗi giờ.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db;
use laravel::time::Timestamp;
use serde_json::json;

use crate::services::activity_log::{ACTION_USER_ACCESS_EXPIRED, ActivityLogService, SUBJECT_TYPE_USER};
use crate::services::permissions::{self, UserAccessChange};

/// Hạn theo id vai trò và theo id quyền; mục không có ở đây là không có hạn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Expirations {
    pub roles: BTreeMap<u64, Timestamp>,
    pub permissions: BTreeMap<u64, Timestamp>,
}

fn now() -> Timestamp {
    laravel::now().into()
}

pub async fn of(user_id: u64) -> laravel::Result<Expirations> {
    let rows =
        db::query!("SELECT role_id, permission_id, expires_at FROM access_expirations WHERE user_id = {user_id}")
            .select()
            .await?;
    let mut out = Expirations::default();
    for row in &rows {
        let expires_at: Timestamp = row.try_get("expires_at")?;
        if let Some(role_id) = row.try_get::<Option<u64>>("role_id")? {
            out.roles.insert(role_id, expires_at);
        }
        if let Some(permission_id) = row.try_get::<Option<u64>>("permission_id")? {
            out.permissions.insert(permission_id, expires_at);
        }
    }
    Ok(out)
}

/// Thay toàn bộ hạn của một người. Gọi `expire_user` trước: xóa hạn của một vai trò đã hết hạn mà
/// chưa gỡ vai trò sẽ làm nó sống lại.
pub async fn replace(user_id: u64, expirations: &Expirations) -> laravel::Result<()> {
    let now = now();
    db::transaction(async |_tx| {
        db::query!("DELETE FROM access_expirations WHERE user_id = {user_id}")
            .update()
            .await?;
        for (&role_id, &expires_at) in &expirations.roles {
            db::query!(
                "INSERT INTO access_expirations (user_id, role_id, expires_at, created_at, updated_at) \
                 VALUES ({user_id}, {role_id}, {expires_at}, {now}, {now})"
            )
            .insert()
            .await?;
        }
        for (&permission_id, &expires_at) in &expirations.permissions {
            db::query!(
                "INSERT INTO access_expirations (user_id, permission_id, expires_at, created_at, updated_at) \
                 VALUES ({user_id}, {permission_id}, {expires_at}, {now}, {now})"
            )
            .insert()
            .await?;
        }
        Ok(())
    })
    .await
}

/// Gỡ hẳn mọi vai trò và quyền đã hết hạn. Trả số người bị ảnh hưởng.
pub async fn expire_due() -> laravel::Result<usize> {
    let now = now();
    let user_ids = db::query!("SELECT DISTINCT user_id FROM access_expirations WHERE expires_at <= {now}")
        .select()
        .await?
        .iter()
        .map(|row| row.try_get::<u64>("user_id"))
        .collect::<laravel::Result<BTreeSet<u64>>>()?;
    for &user_id in &user_ids {
        Box::pin(expire_user(user_id)).await?;
    }
    Ok(user_ids.len())
}

/// Gỡ phần đã hết hạn của một người và ghi nhật ký.
pub async fn expire_user(user_id: u64) -> laravel::Result<()> {
    let now = now();
    let change = db::transaction(async |_tx| {
        let rows = db::query!(
            "DELETE FROM access_expirations WHERE user_id = {user_id} AND expires_at <= {now} \
             RETURNING role_id, permission_id"
        )
        .select()
        .await?;
        let mut change = UserAccessChange::default();
        for row in &rows {
            change.remove_roles.extend(row.try_get::<Option<u64>>("role_id")?);
            change
                .remove_permissions
                .extend(row.try_get::<Option<u64>>("permission_id")?);
        }
        if !rows.is_empty() {
            // Giao dịch lồng nhau: để trên heap, stack 2 MiB của bản debug không chứa đủ.
            Box::pin(permissions::change_user_access(user_id, &change)).await?;
        }
        Ok(change)
    })
    .await?;
    if change.remove_roles.is_empty() && change.remove_permissions.is_empty() {
        return Ok(());
    }
    let properties = json!({
        "old": permissions::access_names(&change.remove_roles, &change.remove_permissions).await?,
        "new": null,
    });
    ActivityLogService::record_subject(
        None,
        ACTION_USER_ACCESS_EXPIRED,
        SUBJECT_TYPE_USER,
        user_id,
        Some(properties),
    )
    .await;
    Ok(())
}
