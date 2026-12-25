//! Backend spatie-laravel-permission. Moi ham ghi vao nam bang phan quyen di qua thu vien.

use std::collections::HashSet;

use laravel::container::Inject;
use laravel::db::{self, FromRow, col};
use spatie_permission::{Identifier, Registrar, Role, Scope, Subject};

use super::{FolderPermissions, GUARD, MODEL_TYPE};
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
