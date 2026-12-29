//! Backend spatie-laravel-permission. Moi ham ghi vao nam bang phan quyen di qua thu vien.

use std::collections::{HashMap, HashSet};

use laravel::container::Inject;
use laravel::db::{self, FromRow, col, values};
use spatie_permission::{Identifier, Permission as SpatiePermission, Registrar, Role, Scope, Subject};

use super::{FolderPermissions, GUARD, MODEL_TYPE, PermissionRef, PermissionSummary, RoleSummary};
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

pub async fn folder_permissions(user_id: u64, folder_id: u64) -> laravel::Result<FolderPermissions> {
    if has_role(user_id, "admin").await? {
        return Ok(FolderPermissions::all_true());
    }
    Ok(FolderPermissions {
        create: has_permission(user_id, &format!("Folder.{folder_id}.create")).await?,
        read: has_permission(user_id, &format!("Folder.{folder_id}.read")).await?,
        update: has_permission(user_id, &format!("Folder.{folder_id}.update")).await?,
        delete: has_permission(user_id, &format!("Folder.{folder_id}.delete")).await?,
    })
}

/// Map folder_id -> bo 4 quyen hieu luc cua user (truc tiep hoac qua role, guard
/// `api`; khong gom admin toan cuc), bang MOT truy van chi doc. Cho noi can
/// quyet dinh tren nhieu folder cung mot luc (liet ke WebDAV) thay vai lan
/// `folder_permissions` (5 truy van moi folder). Cung ngu nghia tung ten
/// `Folder.{id}.{perm}` voi `has_permission`.
pub async fn all_folder_permissions(user_id: u64) -> laravel::Result<HashMap<u64, FolderPermissions>> {
    check_user_id(user_id)?;
    let rows = db::query!(
        "SELECT DISTINCT p.name FROM permissions p \
         WHERE p.guard_name = {GUARD} AND p.name LIKE 'Folder.%' AND ( \
           EXISTS (SELECT 1 FROM model_has_permissions mp \
                   WHERE mp.permission_id = p.id AND mp.model_type = {MODEL_TYPE} AND mp.model_id = {user_id}) \
           OR EXISTS (SELECT 1 FROM role_has_permissions rp \
                      JOIN roles r ON r.id = rp.role_id AND r.guard_name = {GUARD} \
                      JOIN model_has_roles mr ON mr.role_id = rp.role_id \
                   WHERE rp.permission_id = p.id AND mr.model_type = {MODEL_TYPE} AND mr.model_id = {user_id})) \
         ORDER BY p.name"
    )
    .select()
    .await?;
    let mut out: HashMap<u64, FolderPermissions> = HashMap::new();
    for row in rows {
        let name: String = row.try_get("name")?;
        let mut parts = name.split('.');
        if parts.next() != Some("Folder") {
            continue;
        }
        let (Some(id), Some(perm), None) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Ok(id) = id.parse::<u64>() else {
            continue;
        };
        let entry = out.entry(id).or_insert(FolderPermissions {
            create: false,
            read: false,
            update: false,
            delete: false,
        });
        match perm {
            "create" => entry.create = true,
            "read" => entry.read = true,
            "update" => entry.update = true,
            "delete" => entry.delete = true,
            _ => {}
        }
    }
    Ok(out)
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

#[derive(FromRow)]
struct CatalogRow {
    id: i64,
    name: String,
    guard_name: String,
    created_at: Option<laravel::time::Timestamp>,
}

pub async fn list_roles(search: Option<&str>) -> laravel::Result<Vec<RoleSummary>> {
    let guard = GUARD;
    let model_type = MODEL_TYPE;
    let needle = search.map(str::trim).filter(|s| !s.is_empty()).map(str::to_lowercase);

    let rows: Vec<CatalogRow> = db::table("roles")
        .filter(col("guard_name").eq(guard))
        .order_by(col("id").asc())
        .get()
        .await?;

    let role_perm_rows = db::query!(
        "SELECT rp.role_id AS role_id, p.id AS perm_id, p.name AS perm_name \
         FROM role_has_permissions rp \
         JOIN permissions p ON p.id = rp.permission_id \
         WHERE p.guard_name = {guard} \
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

    let rows: Vec<CatalogRow> = db::table("permissions")
        .filter(col("guard_name").eq(guard))
        .order_by(col("id").asc())
        .get()
        .await?;

    let perm_role_rows = db::query!(
        "SELECT rp.permission_id AS perm_id, r.id AS role_id, r.name AS role_name \
         FROM role_has_permissions rp \
         JOIN roles r ON r.id = rp.role_id \
         WHERE r.guard_name = {guard} \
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

pub async fn create_permission(name: &str) -> laravel::Result<u64> {
    let perm = registrar().await?.create_permission(name, GUARD).await?;
    from_db_id(perm.id)
}

pub async fn rename_permission(id: u64, name: &str) -> laravel::Result<()> {
    db::table("permissions")
        .filter(col("id").eq(to_db_id(id)?) & col("guard_name").eq(GUARD))
        .update(values! { name: name, updated_at: laravel::now() })
        .await?;
    registrar().await?.forget_cached_permissions().await
}

pub async fn delete_permission(id: u64) -> laravel::Result<()> {
    let perm = SpatiePermission::query()
        .filter(SpatiePermission::id.eq(to_db_id(id)?) & SpatiePermission::guard_name.eq(GUARD))
        .first_or_fail()
        .await?;
    registrar().await?.delete_permission(&perm).await
}
