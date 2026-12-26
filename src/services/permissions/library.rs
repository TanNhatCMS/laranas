//! Backend spatie-laravel-permission. Moi ham ghi vao nam bang phan quyen di qua thu vien.

use std::collections::{BTreeSet, HashMap, HashSet};

use laravel::container::Inject;
use laravel::db::{self, FromRow, col, values};
use spatie_permission::{Identifier, Permission as SpatiePermission, Registrar, Role, Scope, Subject};

use super::{
    CatalogPage, CatalogQuery, CatalogRefusal, FolderPermissions, GUARD, MODEL_TYPE, PermissionRef, PermissionSummary,
    RolePermissionChange, RoleSummary, is_folder_entry,
};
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

/// Danh muc vai tro/quyen: thu muc xep sau cung vi moi thu muc co ba vai tro va bon quyen rieng.
async fn catalog_rows(table: Table, query: &CatalogQuery) -> laravel::Result<(Vec<CatalogRow>, i64)> {
    let (guard, kind) = (GUARD, query.kind.as_str());
    let escaped = query
        .search
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    // `LOWER` cua PostgreSQL co the khong doi chu co dau (locale C), nen so ca dang nguoi dung go.
    let (typed, lowered) = (format!("%{escaped}%"), format!("%{}%", escaped.to_lowercase()));
    let esc = "\\";
    let (limit, offset) = (query.per_page, (query.page - 1) * query.per_page);
    let (rows, total) = match table {
        Table::Roles => (
            db::query!(
                "SELECT id, name, guard_name, created_at FROM roles WHERE guard_name = {guard} \
                 AND (name LIKE CAST({typed} AS TEXT) ESCAPE CAST({esc} AS TEXT) \
                   OR LOWER(name) LIKE CAST({lowered} AS TEXT) ESCAPE CAST({esc} AS TEXT)) \
                 AND CAST({kind} AS TEXT) IN ('all', CASE WHEN name LIKE 'Folder.%' THEN 'folder' \
                   WHEN name IN ('admin', 'manager', 'member') THEN 'system' ELSE 'custom' END) \
                 ORDER BY CASE WHEN name LIKE 'Folder.%' THEN 1 ELSE 0 END, id LIMIT {limit} OFFSET {offset}"
            )
            .select()
            .await?,
            db::query!(
                "SELECT COUNT(*) FROM roles WHERE guard_name = {guard} \
                 AND (name LIKE CAST({typed} AS TEXT) ESCAPE CAST({esc} AS TEXT) \
                   OR LOWER(name) LIKE CAST({lowered} AS TEXT) ESCAPE CAST({esc} AS TEXT)) \
                 AND CAST({kind} AS TEXT) IN ('all', CASE WHEN name LIKE 'Folder.%' THEN 'folder' \
                   WHEN name IN ('admin', 'manager', 'member') THEN 'system' ELSE 'custom' END)"
            )
            .scalar::<i64>()
            .await?,
        ),
        Table::Permissions => (
            db::query!(
                "SELECT id, name, guard_name, created_at FROM permissions WHERE guard_name = {guard} \
                 AND (name LIKE CAST({typed} AS TEXT) ESCAPE CAST({esc} AS TEXT) \
                   OR LOWER(name) LIKE CAST({lowered} AS TEXT) ESCAPE CAST({esc} AS TEXT)) \
                 AND CAST({kind} AS TEXT) IN ('all', CASE WHEN name LIKE 'Folder.%' THEN 'folder' ELSE 'custom' END) \
                 ORDER BY CASE WHEN name LIKE 'Folder.%' THEN 1 ELSE 0 END, id LIMIT {limit} OFFSET {offset}"
            )
            .select()
            .await?,
            db::query!(
                "SELECT COUNT(*) FROM permissions WHERE guard_name = {guard} \
                 AND (name LIKE CAST({typed} AS TEXT) ESCAPE CAST({esc} AS TEXT) \
                   OR LOWER(name) LIKE CAST({lowered} AS TEXT) ESCAPE CAST({esc} AS TEXT)) \
                 AND CAST({kind} AS TEXT) IN ('all', CASE WHEN name LIKE 'Folder.%' THEN 'folder' ELSE 'custom' END)"
            )
            .scalar::<i64>()
            .await?,
        ),
    };
    let rows = rows
        .iter()
        .map(|row| {
            Ok(CatalogRow {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                guard_name: row.try_get("guard_name")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    Ok((rows, total.unwrap_or(0)))
}

#[derive(Clone, Copy)]
enum Table {
    Roles,
    Permissions,
}

struct CatalogRow {
    id: i64,
    name: String,
    guard_name: String,
    created_at: Option<laravel::time::Timestamp>,
}

/// Gom cac dong `(owner_id, id, name)` theo `owner_id`.
fn refs_by_owner(rows: &[db::Row]) -> laravel::Result<HashMap<i64, Vec<PermissionRef>>> {
    let mut refs: HashMap<i64, Vec<PermissionRef>> = HashMap::new();
    for row in rows {
        refs.entry(row.try_get("owner_id")?).or_default().push(PermissionRef {
            id: from_db_id(row.try_get("id")?)?,
            name: row.try_get("name")?,
        });
    }
    Ok(refs)
}

fn counts_by_owner(rows: &[db::Row]) -> laravel::Result<HashMap<i64, i64>> {
    rows.iter()
        .map(|row| Ok((row.try_get("owner_id")?, row.try_get("cnt")?)))
        .collect()
}

pub async fn list_roles(query: &CatalogQuery) -> laravel::Result<CatalogPage<RoleSummary>> {
    let (rows, total) = catalog_rows(Table::Roles, query).await?;
    let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
    if ids.is_empty() {
        return Ok(CatalogPage {
            items: Vec::new(),
            total,
        });
    }
    let model_type = MODEL_TYPE;
    let mut granted = refs_by_owner(
        &db::query!(
            "SELECT rp.role_id AS owner_id, p.id AS id, p.name AS name FROM role_has_permissions rp \
             JOIN permissions p ON p.id = rp.permission_id WHERE rp.role_id IN ({...ids}) ORDER BY p.name"
        )
        .select()
        .await?,
    )?;
    let users = counts_by_owner(
        &db::query!(
            "SELECT role_id AS owner_id, CAST(COUNT(*) AS BIGINT) AS cnt FROM model_has_roles \
             WHERE model_type = {model_type} AND role_id IN ({...ids}) GROUP BY role_id"
        )
        .select()
        .await?,
    )?;
    let items = rows
        .into_iter()
        .map(|row| {
            Ok(RoleSummary {
                id: from_db_id(row.id)?,
                users_count: users.get(&row.id).copied().unwrap_or(0),
                permissions: granted.remove(&row.id).unwrap_or_default(),
                name: row.name,
                guard_name: row.guard_name,
                created_at: row.created_at,
            })
        })
        .collect::<laravel::Result<_>>()?;
    Ok(CatalogPage { items, total })
}

pub async fn list_permissions(query: &CatalogQuery) -> laravel::Result<CatalogPage<PermissionSummary>> {
    let (rows, total) = catalog_rows(Table::Permissions, query).await?;
    let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
    if ids.is_empty() {
        return Ok(CatalogPage {
            items: Vec::new(),
            total,
        });
    }
    let model_type = MODEL_TYPE;
    let mut holders = refs_by_owner(
        &db::query!(
            "SELECT rp.permission_id AS owner_id, r.id AS id, r.name AS name FROM role_has_permissions rp \
             JOIN roles r ON r.id = rp.role_id WHERE rp.permission_id IN ({...ids}) ORDER BY r.name"
        )
        .select()
        .await?,
    )?;
    let users = counts_by_owner(
        &db::query!(
            "SELECT permission_id AS owner_id, CAST(COUNT(*) AS BIGINT) AS cnt FROM model_has_permissions \
             WHERE model_type = {model_type} AND permission_id IN ({...ids}) GROUP BY permission_id"
        )
        .select()
        .await?,
    )?;
    let items = rows
        .into_iter()
        .map(|row| {
            Ok(PermissionSummary {
                id: from_db_id(row.id)?,
                users_count: users.get(&row.id).copied().unwrap_or(0),
                roles: holders.remove(&row.id).unwrap_or_default(),
                name: row.name,
                guard_name: row.guard_name,
                created_at: row.created_at,
            })
        })
        .collect::<laravel::Result<_>>()?;
    Ok(CatalogPage { items, total })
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

/// Trung ten la tu choi, khong phai loi 500; loi khac giu nguyen.
fn or_taken<T>(result: laravel::Result<T>) -> laravel::Result<Result<T, CatalogRefusal>> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(error) if db::is_unique_violation(&error) => Ok(Err(CatalogRefusal::NameTaken)),
        Err(error) => Err(error),
    }
}

/// Quyen gan duoc cho vai tro: ton tai va khong phai quyen thu muc. Quyen thu muc chi di qua
/// thanh vien cua thu muc, neu khong nguoi mang vai tro vao duoc ma khong hien trong danh sach.
async fn assignable_permissions(ids: &[u64]) -> laravel::Result<Option<Vec<SpatiePermission>>> {
    let ids: BTreeSet<u64> = ids.iter().copied().collect();
    let Ok(ids) = ids.into_iter().map(i64::try_from).collect::<Result<Vec<i64>, _>>() else {
        return Ok(None);
    };
    if ids.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let wanted = ids.len();
    let found = SpatiePermission::query()
        .filter(SpatiePermission::guard_name.eq(GUARD) & SpatiePermission::id.is_in(ids))
        .order_by(SpatiePermission::name)
        .get()
        .await?;
    Ok((found.len() == wanted && !found.iter().any(|p| is_folder_entry(&p.name))).then_some(found))
}

fn names(permissions: &[SpatiePermission]) -> Vec<String> {
    permissions.iter().map(|p| p.name.clone()).collect()
}

/// Tao vai tro cung quyen ban dau trong mot transaction.
pub async fn create_role(
    name: &str,
    permission_ids: &[u64],
) -> laravel::Result<Result<RolePermissionChange, CatalogRefusal>> {
    let Some(granted) = assignable_permissions(permission_ids).await? else {
        return Ok(Err(CatalogRefusal::PermissionNotAssignable));
    };
    let registrar = registrar().await?;
    let created = db::transaction(async |_| {
        let role = registrar.create_role(name, GUARD, None).await?;
        if !granted.is_empty() {
            registrar.role(&role).await?.sync_permissions(granted.iter()).await?;
        }
        from_db_id(role.id)
    })
    .await;
    Ok(or_taken(created)?.map(|role_id| RolePermissionChange {
        role_id,
        old: Vec::new(),
        new: names(&granted),
    }))
}

pub async fn rename_role(id: u64, name: &str) -> laravel::Result<Result<(), CatalogRefusal>> {
    let id = to_db_id(id)?;
    let renamed = db::transaction(async |_| {
        db::table("roles")
            .filter(col("id").eq(id) & col("guard_name").eq(GUARD))
            .update(values! { name: name, updated_at: laravel::now() })
            .await
    })
    .await;
    if let Err(refusal) = or_taken(renamed)? {
        return Ok(Err(refusal));
    }
    registrar().await?.forget_cached_permissions().await?;
    Ok(Ok(()))
}

pub async fn delete_role(id: u64) -> laravel::Result<()> {
    let role = Role::query()
        .filter(Role::id.eq(to_db_id(id)?) & Role::guard_name.eq(GUARD))
        .first_or_fail()
        .await?;
    registrar().await?.delete_role(&role).await
}

pub async fn sync_role_permissions(
    role_id: u64,
    permission_ids: &[u64],
) -> laravel::Result<Result<RolePermissionChange, CatalogRefusal>> {
    let Some(granted) = assignable_permissions(permission_ids).await? else {
        return Ok(Err(CatalogRefusal::PermissionNotAssignable));
    };
    let role = Role::query()
        .filter(Role::id.eq(to_db_id(role_id)?) & Role::guard_name.eq(GUARD))
        .first_or_fail()
        .await?;
    let registrar = registrar().await?;
    let id = role.id;
    let old = db::transaction(async |_| {
        let old = db::query!(
            "SELECT p.name AS name FROM role_has_permissions rp JOIN permissions p ON p.id = rp.permission_id \
             WHERE rp.role_id = {id} ORDER BY p.name"
        )
        .select()
        .await?
        .iter()
        .map(|row| row.try_get::<String>("name"))
        .collect::<laravel::Result<Vec<_>>>()?;
        registrar.role(&role).await?.sync_permissions(granted.iter()).await?;
        Ok(old)
    })
    .await?;
    Ok(Ok(RolePermissionChange {
        role_id,
        old,
        new: names(&granted),
    }))
}

pub async fn create_permission(name: &str) -> laravel::Result<Result<u64, CatalogRefusal>> {
    let registrar = registrar().await?;
    or_taken(db::transaction(async |_| from_db_id(registrar.create_permission(name, GUARD).await?.id)).await)
}

pub async fn rename_permission(id: u64, name: &str) -> laravel::Result<Result<(), CatalogRefusal>> {
    let id = to_db_id(id)?;
    let renamed = db::transaction(async |_| {
        db::table("permissions")
            .filter(col("id").eq(id) & col("guard_name").eq(GUARD))
            .update(values! { name: name, updated_at: laravel::now() })
            .await
    })
    .await;
    if let Err(refusal) = or_taken(renamed)? {
        return Ok(Err(refusal));
    }
    registrar().await?.forget_cached_permissions().await?;
    Ok(Ok(()))
}

pub async fn delete_permission(id: u64) -> laravel::Result<()> {
    let perm = SpatiePermission::query()
        .filter(SpatiePermission::id.eq(to_db_id(id)?) & SpatiePermission::guard_name.eq(GUARD))
        .first_or_fail()
        .await?;
    registrar().await?.delete_permission(&perm).await
}
