//! Backend spatie-laravel-permission. Moi ham ghi vao nam bang phan quyen di qua thu vien.

use std::collections::{HashMap, HashSet};

use laravel::container::Inject;
use laravel::db::{self, FromRow, col, values};
use spatie_permission::{Identifier, Permission as SpatiePermission, Registrar, Role, Scope, Subject};

use super::{GUARD, MODEL_TYPE, PermissionRef, PermissionSummary, RoleSummary, UserAccessChange};
use crate::models::User;

pub async fn registrar() -> laravel::Result<Inject<Registrar<Role>>> {
    laravel::resolve::<Registrar<Role>>().await
}

/// Danh tinh phan quyen cua user, khong can session hay `Request`.
pub(super) fn subject(user_id: u64) -> Subject {
    Subject::new(MODEL_TYPE, user_id, GUARD)
}

pub(super) fn is_missing_role(error: &laravel::Error) -> bool {
    matches!(
        error.downcast_ref::<spatie_permission::Error>(),
        Some(spatie_permission::Error::RoleDoesNotExist(..))
    )
}

pub(super) fn is_missing_permission(error: &laravel::Error) -> bool {
    matches!(
        error.downcast_ref::<spatie_permission::Error>(),
        Some(spatie_permission::Error::PermissionDoesNotExist(..))
    )
}

pub async fn find_role_opt(name: &str) -> laravel::Result<Option<Role>> {
    match registrar()
        .await?
        .find_role(Identifier::Name(name.into()), GUARD, None)
        .await
    {
        Ok(role) => Ok(Some(role)),
        Err(error) if is_missing_role(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

pub async fn find_permission_opt(name: &str) -> laravel::Result<Option<spatie_permission::Permission>> {
    match registrar()
        .await?
        .find_permission(Identifier::Name(name.into()), GUARD)
        .await
    {
        Ok(permission) => Ok(Some(permission)),
        Err(error) if is_missing_permission(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// ID user lon hon `i64::MAX` khong the ton tai trong cot BIGINT: tra loi thay vi ghi/panic.
fn check_user_id(user_id: u64) -> laravel::Result<()> {
    i64::try_from(user_id)
        .map(drop)
        .map_err(|_| laravel::Error::msg(format!("user_id {user_id} vuot qua i64::MAX")))
}

/// Ma so tu app (u64) sang khoa BIGINT (i64) cua thu vien.
fn to_db_id(id: u64) -> laravel::Result<i64> {
    i64::try_from(id).map_err(|_| laravel::Error::msg(format!("id {id} vuot qua i64::MAX")))
}
/// Khoa BIGINT (i64) cua thu vien sang ma so app (u64); tu choi gia tri am.
fn from_db_id(id: i64) -> laravel::Result<u64> {
    u64::try_from(id).map_err(|_| laravel::Error::msg(format!("id {id} am, khong doi duoc sang u64")))
}
const SCOPE: Scope<'static> = Scope {
    guard: GUARD,
    team: None,
};

pub async fn role_names(user_id: u64) -> laravel::Result<Vec<String>> {
    check_user_id(user_id)?;
    registrar().await?.user(subject(user_id))?.get_role_names().await
}

#[derive(FromRow)]
struct NameRow {
    name: String,
}

#[derive(FromRow)]
struct RolePivotRow {
    role_id: u64,
    created_at: Option<laravel::time::Timestamp>,
}

/// Truy van tho chi doc: `Registrar` khong tra `created_at` cua dong pivot.
pub async fn roles_with_created_at(user_id: u64) -> laravel::Result<Vec<(String, Option<laravel::time::Timestamp>)>> {
    check_user_id(user_id)?;
    let pivots: Vec<RolePivotRow> = db::table("model_has_roles")
        .filter(col("model_id").eq(user_id) & col("model_type").eq(MODEL_TYPE))
        .get()
        .await?;
    let mut out = Vec::new();
    for pivot in pivots {
        let role: Option<NameRow> = db::table("roles")
            .filter(col("id").eq(pivot.role_id) & col("guard_name").eq(GUARD))
            .first()
            .await?;
        if let Some(role) = role {
            out.push((role.name, pivot.created_at));
        }
    }
    Ok(out)
}

pub async fn has_role(user_id: u64, role: &str) -> laravel::Result<bool> {
    check_user_id(user_id)?;
    registrar().await?.user(subject(user_id))?.has_role(role).await
}

pub async fn has_permission(user_id: u64, permission: &str) -> laravel::Result<bool> {
    check_user_id(user_id)?;
    registrar()
        .await?
        .user(subject(user_id))?
        .check_permission_to(permission)
        .await
}

pub async fn role_id_by_name(name: &str) -> laravel::Result<Option<u64>> {
    find_role_opt(name).await?.map(|role| from_db_id(role.id)).transpose()
}

pub async fn permission_id_by_name(name: &str) -> laravel::Result<Option<u64>> {
    find_permission_opt(name)
        .await?
        .map(|permission| from_db_id(permission.id))
        .transpose()
}
pub async fn ensure_role(name: &str) -> laravel::Result<u64> {
    if let Some(role) = find_role_opt(name).await? {
        return from_db_id(role.id);
    }
    let registrar = registrar().await?;
    // Savepoint: loi tao (vd tranh chap trung khoa) khong lam hong giao dich bao ngoai.
    let created = laravel::db::transaction(async |_| registrar.create_role(name, GUARD, None).await).await;
    match created {
        Ok(role) => from_db_id(role.id),
        Err(error) => match find_role_opt(name).await? {
            Some(role) => from_db_id(role.id),
            None => Err(error),
        },
    }
}

pub async fn ensure_permission(name: &str) -> laravel::Result<u64> {
    if let Some(permission) = find_permission_opt(name).await? {
        return from_db_id(permission.id);
    }
    let registrar = registrar().await?;
    let created = laravel::db::transaction(async |_| registrar.create_permission(name, GUARD).await).await;
    match created {
        Ok(permission) => from_db_id(permission.id),
        Err(error) => match find_permission_opt(name).await? {
            Some(permission) => from_db_id(permission.id),
            None => Err(error),
        },
    }
}

pub async fn give_permission_to_role(role_id: u64, permission_id: u64) -> laravel::Result<()> {
    let role = Role::query()
        .filter(Role::id.eq(to_db_id(role_id)?))
        .first_or_fail()
        .await?;
    registrar()
        .await?
        .role(&role)
        .await?
        .give_permission_to(to_db_id(permission_id)?)
        .await
}

pub async fn assign_role(user_id: u64, role_name: &str) -> laravel::Result<()> {
    check_user_id(user_id)?;
    let role_id = ensure_role(role_name).await?;
    registrar()
        .await?
        .user(subject(user_id))?
        .assign_role(to_db_id(role_id)?)
        .await
}

pub async fn remove_role(user_id: u64, role_name: &str) -> laravel::Result<()> {
    check_user_id(user_id)?;
    match registrar().await?.user(subject(user_id))?.remove_role(role_name).await {
        Err(error) if is_missing_role(&error) => Ok(()),
        result => result,
    }
}

/// Query `User` co role toan cuc; `None` khi role khong ton tai.
async fn role_members(name: &str) -> laravel::Result<Option<laravel::db::Builder<User>>> {
    let roles = [Identifier::Name(name.to_owned())];
    match registrar()
        .await?
        .query_role(&SCOPE, &roles, false, User::query())
        .await
    {
        Ok(query) => Ok(Some(query)),
        Err(error) if is_missing_role(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

pub async fn user_ids_with_role(name: &str) -> laravel::Result<HashSet<u64>> {
    let Some(query) = role_members(name).await? else {
        return Ok(HashSet::new());
    };
    let ids: Vec<u64> = query.pluck(User::id).await?;
    Ok(ids.into_iter().collect())
}

pub async fn user_ids_with_any_role(names: &[String]) -> laravel::Result<HashSet<u64>> {
    if names.is_empty() {
        return Ok(HashSet::new());
    }
    let (guard, model_type) = (GUARD, MODEL_TYPE);
    db::query!(
        "SELECT DISTINCT m.model_id AS id FROM model_has_roles m JOIN roles r ON r.id = m.role_id \
         WHERE r.guard_name = {guard} AND m.model_type = {model_type} AND r.name IN ({...names})"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get::<u64>("id"))
    .collect()
}

pub async fn count_users_with_role(name: &str) -> laravel::Result<u64> {
    match role_members(name).await? {
        Some(query) => query.count().await,
        None => Ok(0),
    }
}

pub async fn users_with_role(role_name: &str) -> laravel::Result<Vec<User>> {
    match role_members(role_name).await? {
        Some(query) => query.order_by(User::id).get().await,
        None => Ok(Vec::new()),
    }
}

struct CatalogRow {
    id: i64,
    name: String,
    guard_name: String,
    created_at: Option<laravel::time::Timestamp>,
}

fn catalog_row(row: &db::Row) -> laravel::Result<CatalogRow> {
    Ok(CatalogRow {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        guard_name: row.try_get("guard_name")?,
        created_at: row.try_get("created_at")?,
    })
}

pub async fn list_roles(search: Option<&str>) -> laravel::Result<Vec<RoleSummary>> {
    let guard = GUARD;
    let model_type = MODEL_TYPE;
    let needle = search.map(str::trim).filter(|s| !s.is_empty()).map(str::to_lowercase);

    // Vai trò thư mục (`Folder.*`) sinh ra theo từng thư mục, không thuộc danh mục hệ thống.
    let rows = db::query!(
        "SELECT id, name, guard_name, created_at FROM roles \
         WHERE guard_name = {guard} AND name NOT LIKE 'Folder.%' ORDER BY id"
    )
    .select()
    .await?
    .iter()
    .map(catalog_row)
    .collect::<laravel::Result<Vec<_>>>()?;

    let role_perm_rows = db::query!(
        "SELECT rp.role_id AS role_id, p.id AS perm_id, p.name AS perm_name \
         FROM role_has_permissions rp \
         JOIN permissions p ON p.id = rp.permission_id \
         WHERE p.guard_name = {guard} AND p.name NOT LIKE 'Folder.%' \
         ORDER BY p.name ASC"
    )
    .select()
    .await?;

    let mut perms_by_role: HashMap<i64, Vec<PermissionRef>> = HashMap::new();
    for r in &role_perm_rows {
        let role_id: i64 = r.try_get("role_id")?;
        let perm_id = from_db_id(r.try_get::<i64>("perm_id")?)?;
        let perm_name: String = r.try_get("perm_name")?;
        perms_by_role.entry(role_id).or_default().push(PermissionRef {
            id: perm_id,
            name: perm_name,
        });
    }

    let user_count_rows = db::query!(
        "SELECT m.role_id AS role_id, CAST(COUNT(*) AS BIGINT) AS cnt \
         FROM model_has_roles m \
         WHERE m.model_type = {model_type} \
         GROUP BY m.role_id"
    )
    .select()
    .await?;

    let mut counts: HashMap<i64, u64> = HashMap::new();
    for r in &user_count_rows {
        let role_id: i64 = r.try_get("role_id")?;
        let cnt: i64 = r.try_get("cnt")?;
        counts.insert(role_id, u64::try_from(cnt).unwrap_or(0));
    }

    let mut out = Vec::new();
    for row in rows {
        if let Some(ref q) = needle
            && !row.name.to_lowercase().contains(q)
        {
            continue;
        }
        let id = from_db_id(row.id)?;
        out.push(RoleSummary {
            id,
            name: row.name,
            guard_name: row.guard_name,
            users_count: counts.get(&row.id).copied().unwrap_or(0),
            permissions: perms_by_role.remove(&row.id).unwrap_or_default(),
            created_at: row.created_at,
        });
    }
    Ok(out)
}

pub async fn list_permissions(search: Option<&str>) -> laravel::Result<Vec<PermissionSummary>> {
    let guard = GUARD;
    let model_type = MODEL_TYPE;
    let needle = search.map(str::trim).filter(|s| !s.is_empty()).map(str::to_lowercase);

    let rows = db::query!(
        "SELECT id, name, guard_name, created_at FROM permissions \
         WHERE guard_name = {guard} AND name NOT LIKE 'Folder.%' ORDER BY id"
    )
    .select()
    .await?
    .iter()
    .map(catalog_row)
    .collect::<laravel::Result<Vec<_>>>()?;

    let perm_role_rows = db::query!(
        "SELECT rp.permission_id AS perm_id, r.id AS role_id, r.name AS role_name \
         FROM role_has_permissions rp \
         JOIN roles r ON r.id = rp.role_id \
         WHERE r.guard_name = {guard} AND r.name NOT LIKE 'Folder.%' \
         ORDER BY r.name ASC"
    )
    .select()
    .await?;

    let mut roles_by_perm: HashMap<i64, Vec<PermissionRef>> = HashMap::new();
    for r in &perm_role_rows {
        let perm_id: i64 = r.try_get("perm_id")?;
        let role_id = from_db_id(r.try_get::<i64>("role_id")?)?;
        let role_name: String = r.try_get("role_name")?;
        roles_by_perm.entry(perm_id).or_default().push(PermissionRef {
            id: role_id,
            name: role_name,
        });
    }

    let user_count_rows = db::query!(
        "SELECT m.permission_id AS perm_id, CAST(COUNT(*) AS BIGINT) AS cnt \
         FROM model_has_permissions m \
         WHERE m.model_type = {model_type} \
         GROUP BY m.permission_id"
    )
    .select()
    .await?;

    let mut counts: HashMap<i64, u64> = HashMap::new();
    for r in &user_count_rows {
        let perm_id: i64 = r.try_get("perm_id")?;
        let cnt: i64 = r.try_get("cnt")?;
        counts.insert(perm_id, u64::try_from(cnt).unwrap_or(0));
    }

    let mut out = Vec::new();
    for row in rows {
        if let Some(ref q) = needle
            && !row.name.to_lowercase().contains(q)
        {
            continue;
        }
        let id = from_db_id(row.id)?;
        let roles = roles_by_perm.remove(&row.id).unwrap_or_default();
        let roles_count = roles.len() as u64;
        out.push(PermissionSummary {
            id,
            name: row.name,
            guard_name: row.guard_name,
            roles_count,
            users_count: counts.get(&row.id).copied().unwrap_or(0),
            roles,
            created_at: row.created_at,
        });
    }
    Ok(out)
}

pub async fn find_role_name(id: u64) -> laravel::Result<Option<String>> {
    let row: Option<NameRow> = db::table("roles")
        .filter(col("id").eq(to_db_id(id)?) & col("guard_name").eq(GUARD))
        .first()
        .await?;
    Ok(row.map(|r| r.name))
}

pub async fn find_permission_name(id: u64) -> laravel::Result<Option<String>> {
    let row: Option<NameRow> = db::table("permissions")
        .filter(col("id").eq(to_db_id(id)?) & col("guard_name").eq(GUARD))
        .first()
        .await?;
    Ok(row.map(|r| r.name))
}

pub async fn access_names(role_ids: &[u64], permission_ids: &[u64]) -> laravel::Result<serde_json::Value> {
    let mut roles = Vec::new();
    for &id in role_ids {
        roles.extend(find_role_name(id).await?);
    }
    let mut names: Vec<String> = permission_names(permission_ids).await?.into_values().collect();
    names.sort();
    Ok(serde_json::json!({ "roles": roles, "permissions": names }))
}

pub async fn permission_names(ids: &[u64]) -> laravel::Result<HashMap<u64, String>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut db_ids = Vec::with_capacity(ids.len());
    for &id in ids {
        db_ids.push(to_db_id(id)?);
    }
    let perms = SpatiePermission::query()
        .filter(SpatiePermission::guard_name.eq(GUARD))
        .filter(SpatiePermission::id.is_in(db_ids))
        .get()
        .await?;
    let mut names = HashMap::with_capacity(perms.len());
    for perm in perms {
        names.insert(from_db_id(perm.id)?, perm.name);
    }
    Ok(names)
}

pub async fn create_role(name: &str) -> laravel::Result<u64> {
    let role = registrar().await?.create_role(name, GUARD, None).await?;
    from_db_id(role.id)
}

pub async fn rename_role(id: u64, name: &str) -> laravel::Result<()> {
    db::table("roles")
        .filter(col("id").eq(to_db_id(id)?) & col("guard_name").eq(GUARD))
        .update(values! { name: name, updated_at: laravel::now() })
        .await?;
    registrar().await?.forget_cached_permissions().await
}

pub async fn delete_role(id: u64) -> laravel::Result<()> {
    let role = Role::query()
        .filter(Role::id.eq(to_db_id(id)?) & Role::guard_name.eq(GUARD))
        .first_or_fail()
        .await?;
    registrar().await?.delete_role(&role).await
}

pub async fn sync_role_permissions(role_id: u64, permission_ids: &[u64]) -> laravel::Result<()> {
    let role = Role::query()
        .filter(Role::id.eq(to_db_id(role_id)?) & Role::guard_name.eq(GUARD))
        .first_or_fail()
        .await?;
    let mut ids = Vec::with_capacity(permission_ids.len());
    for &pid in permission_ids {
        ids.push(to_db_id(pid)?);
    }
    let perms = if ids.is_empty() {
        Vec::new()
    } else {
        SpatiePermission::query()
            .filter(SpatiePermission::guard_name.eq(GUARD))
            .filter(SpatiePermission::id.is_in(ids))
            .get()
            .await?
    };
    registrar()
        .await?
        .role(&role)
        .await?
        .sync_permissions(perms.iter())
        .await
}

pub async fn delete_permission(id: u64) -> laravel::Result<()> {
    let perm = SpatiePermission::query()
        .filter(SpatiePermission::id.eq(to_db_id(id)?) & SpatiePermission::guard_name.eq(GUARD))
        .first_or_fail()
        .await?;
    registrar().await?.delete_permission(&perm).await
}

/// Các quyền trong `names` mà user có, trực tiếp hoặc qua vai trò, bằng một truy vấn chỉ đọc.
pub async fn granted_among(user_id: u64, names: &[String]) -> laravel::Result<Vec<String>> {
    check_user_id(user_id)?;
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let now: laravel::time::Timestamp = laravel::now().into();
    db::query!(
        "SELECT DISTINCT p.name AS name FROM permissions p \
         WHERE p.guard_name = {GUARD} AND p.name IN ({...names}) AND ( \
           EXISTS (SELECT 1 FROM model_has_permissions mp \
                   WHERE mp.permission_id = p.id AND mp.model_type = {MODEL_TYPE} AND mp.model_id = {user_id} \
                     AND NOT EXISTS (SELECT 1 FROM access_expirations e WHERE e.user_id = mp.model_id \
                                     AND e.permission_id = p.id AND e.expires_at <= {now})) \
           OR EXISTS (SELECT 1 FROM role_has_permissions rp \
                      JOIN roles r ON r.id = rp.role_id AND r.guard_name = {GUARD} \
                      JOIN model_has_roles mr ON mr.role_id = rp.role_id \
                   WHERE rp.permission_id = p.id AND mr.model_type = {MODEL_TYPE} AND mr.model_id = {user_id} \
                     AND NOT EXISTS (SELECT 1 FROM access_expirations e WHERE e.user_id = mr.model_id \
                                     AND e.role_id = r.id AND e.expires_at <= {now})))"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get::<String>("name"))
    .collect()
}

/// Vai trò tùy chỉnh (không phải vai trò toàn cục hay thư mục) của từng user, bằng một truy vấn.
pub async fn custom_roles_of(user_ids: &[u64]) -> laravel::Result<HashMap<u64, Vec<PermissionRef>>> {
    let mut out: HashMap<u64, Vec<PermissionRef>> = HashMap::new();
    if user_ids.is_empty() {
        return Ok(out);
    }
    let now: laravel::time::Timestamp = laravel::now().into();
    let rows = db::query!(
        "SELECT m.model_id AS user_id, r.id AS role_id, r.name AS name \
         FROM model_has_roles m JOIN roles r ON r.id = m.role_id \
         WHERE m.model_type = {MODEL_TYPE} AND r.guard_name = {GUARD} AND m.model_id IN ({...user_ids}) \
           AND r.name NOT LIKE 'Folder.%' AND r.name NOT IN ('admin', 'manager', 'member') \
           AND NOT EXISTS (SELECT 1 FROM access_expirations e WHERE e.user_id = m.model_id \
                           AND e.role_id = r.id AND e.expires_at <= {now}) \
         ORDER BY r.name"
    )
    .select()
    .await?;
    for row in &rows {
        out.entry(row.try_get("user_id")?).or_default().push(PermissionRef {
            id: row.try_get("role_id")?,
            name: row.try_get("name")?,
        });
    }
    Ok(out)
}

/// Quyền gán thẳng cho user, không gồm quyền có qua vai trò.
pub async fn direct_permissions(user_id: u64) -> laravel::Result<Vec<PermissionRef>> {
    check_user_id(user_id)?;
    registrar()
        .await?
        .user(subject(user_id))?
        .get_direct_permissions()
        .await?
        .into_iter()
        .map(|permission| {
            Ok(PermissionRef {
                id: from_db_id(permission.id)?,
                name: permission.name,
            })
        })
        .collect()
}

/// Thêm và gỡ đúng các vai trò, quyền được nêu. Không dùng `sync_roles`/`sync_permissions` của user:
/// hai hàm đó thay toàn bộ nên sẽ xóa cả vai trò và quyền thư mục.
pub async fn change_user_access(user_id: u64, change: &UserAccessChange) -> laravel::Result<()> {
    check_user_id(user_id)?;
    let registrar = registrar().await?;
    let user = registrar.user(subject(user_id))?;
    db::transaction(async |_tx| {
        for &role in &change.add_roles {
            user.assign_role(to_db_id(role)?).await?;
        }
        for &role in &change.remove_roles {
            user.remove_role(to_db_id(role)?).await?;
        }
        for &permission in &change.add_permissions {
            user.give_permission_to(to_db_id(permission)?).await?;
        }
        for &permission in &change.remove_permissions {
            user.revoke_permission_to(to_db_id(permission)?).await?;
        }
        Ok(())
    })
    .await
}
