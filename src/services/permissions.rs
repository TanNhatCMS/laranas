use laravel::db::{self, FromRow, col, values};
use serde::Serialize;

use crate::models::User;

/// Gia tri `model_type` spatie luu cho User (giong het ban PHP goc de du
/// lieu cu van khop: `App\Models\User`).
pub const MODEL_TYPE: &str = "App\\Models\\User";
/// Guard spatie dung trong DB goc (JWT guard `api`).
pub const GUARD: &str = "api";

/// Bo 4 quyen cua mot folder, tinh cho mot user cu the.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct FolderPermissions {
    pub create: bool,
    pub read: bool,
    pub update: bool,
    pub delete: bool,
}

impl FolderPermissions {
    pub fn all_true() -> Self {
        Self {
            create: true,
            read: true,
            update: true,
            delete: true,
        }
    }

    pub fn from_csv(csv: &str) -> Self {
        let parts: Vec<&str> = csv.split(',').map(str::trim).collect();
        Self {
            create: parts.contains(&"create"),
            read: parts.contains(&"read"),
            update: parts.contains(&"update"),
            delete: parts.contains(&"delete"),
        }
    }
}

#[derive(FromRow)]
struct NameRow {
    name: String,
}

#[derive(FromRow)]
struct IdRow {
    id: u64,
}

#[derive(FromRow)]
struct RoleRow {
    name: String,
}

/// Tat ca ten role cua user (vd `admin`, `Folder.3.admin`).
pub async fn role_names(user_id: u64) -> laravel::Result<Vec<String>> {
    let ids: Vec<u64> = db::table("model_has_roles")
        .filter(col("model_id").eq(user_id) & col("model_type").eq(MODEL_TYPE))
        .pluck("role_id")
        .await?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<NameRow> = db::table("roles").filter(col("id").is_in(&ids)).get().await?;
    Ok(rows.into_iter().map(|r| r.name).collect())
}

/// Ten role cua user kem `created_at` cua dong pivot (dung cho
/// `listFoldersOfUser` — sort theo thoi gian gan role).
pub async fn roles_with_created_at(user_id: u64) -> laravel::Result<Vec<(String, Option<laravel::time::Timestamp>)>> {
    let pivots: Vec<RolePivotRow> = db::table("model_has_roles")
        .filter(col("model_id").eq(user_id) & col("model_type").eq(MODEL_TYPE))
        .get()
        .await?;
    let mut out = Vec::new();
    for pivot in pivots {
        let role: Option<RoleRow> = db::table("roles").filter(col("id").eq(pivot.role_id)).first().await?;
        if let Some(role) = role {
            out.push((role.name, pivot.created_at));
        }
    }
    Ok(out)
}

#[derive(FromRow)]
struct RolePivotRow {
    role_id: u64,
    created_at: Option<laravel::time::Timestamp>,
}

pub async fn has_role(user_id: u64, role: &str) -> laravel::Result<bool> {
    let role_id = role_id_by_name(role).await?;
    let Some(role_id) = role_id else {
        return Ok(false);
    };
    let count = db::table("model_has_roles")
        .filter(col("role_id").eq(role_id) & col("model_id").eq(user_id) & col("model_type").eq(MODEL_TYPE))
        .count()
        .await?;
    Ok(count > 0)
}

/// Spatie `can()`: quyen truc tiep (model_has_permissions) HOAC qua bat ky
/// role nao cua user (role_has_permissions).
pub async fn has_permission(user_id: u64, permission: &str) -> laravel::Result<bool> {
    let Some(perm_id) = permission_id_by_name(permission).await? else {
        return Ok(false);
    };
    let direct = db::table("model_has_permissions")
        .filter(col("permission_id").eq(perm_id) & col("model_id").eq(user_id) & col("model_type").eq(MODEL_TYPE))
        .count()
        .await?;
    if direct > 0 {
        return Ok(true);
    }
    let role_ids: Vec<u64> = db::table("model_has_roles")
        .filter(col("model_id").eq(user_id) & col("model_type").eq(MODEL_TYPE))
        .pluck("role_id")
        .await?;
    if role_ids.is_empty() {
        return Ok(false);
    }
    let via_role = db::table("role_has_permissions")
        .filter(col("permission_id").eq(perm_id) & col("role_id").is_in(&role_ids))
        .count()
        .await?;
    Ok(via_role > 0)
}

/// Bo 4 quyen cua user tren mot folder (admin toan cuc luon pass het).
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
    let row: Option<IdRow> = db::table("roles")
        .filter(col("name").eq(name) & col("guard_name").eq(GUARD))
        .first()
        .await?;
    Ok(row.map(|r| r.id))
}

pub async fn permission_id_by_name(name: &str) -> laravel::Result<Option<u64>> {
    let row: Option<IdRow> = db::table("permissions")
        .filter(col("name").eq(name) & col("guard_name").eq(GUARD))
        .first()
        .await?;
    Ok(row.map(|r| r.id))
}

/// Tao role neu chua co, tra id.
pub async fn ensure_role(name: &str) -> laravel::Result<u64> {
    if let Some(id) = role_id_by_name(name).await? {
        return Ok(id);
    }
    let role: crate::models::Role = laravel::model::create!(crate::models::Role {
        name: name.to_string(),
        guard_name: GUARD.to_string(),
    })
    .await?;
    Ok(role.id)
}

/// Tao permission neu chua co, tra id.
pub async fn ensure_permission(name: &str) -> laravel::Result<u64> {
    if let Some(id) = permission_id_by_name(name).await? {
        return Ok(id);
    }
    let perm: crate::models::Permission = laravel::model::create!(crate::models::Permission {
        name: name.to_string(),
        guard_name: GUARD.to_string(),
    })
    .await?;
    Ok(perm.id)
}

/// Gan permission cho role (bo qua neu da co).
pub async fn give_permission_to_role(role_id: u64, permission_id: u64) -> laravel::Result<()> {
    let count = db::table("role_has_permissions")
        .filter(col("role_id").eq(role_id) & col("permission_id").eq(permission_id))
        .count()
        .await?;
    if count == 0 {
        db::table("role_has_permissions")
            .insert(values! {
                role_id: role_id,
                permission_id: permission_id,
            })
            .await?;
    }
    Ok(())
}

/// Gan role cho user (bo qua neu da co).
pub async fn assign_role(user_id: u64, role_name: &str) -> laravel::Result<()> {
    let role_id = ensure_role(role_name).await?;
    let count = db::table("model_has_roles")
        .filter(col("role_id").eq(role_id) & col("model_id").eq(user_id) & col("model_type").eq(MODEL_TYPE))
        .count()
        .await?;
    if count == 0 {
        db::table("model_has_roles")
            .insert(values! {
                role_id: role_id,
                model_id: user_id,
                model_type: MODEL_TYPE,
            })
            .await?;
    }
    Ok(())
}

/// Go role khoi user (khong doi neu khong co).
pub async fn remove_role(user_id: u64, role_name: &str) -> laravel::Result<()> {
    let Some(role_id) = role_id_by_name(role_name).await? else {
        return Ok(());
    };
    db::table("model_has_roles")
        .filter(col("role_id").eq(role_id) & col("model_id").eq(user_id) & col("model_type").eq(MODEL_TYPE))
        .delete()
        .await?;
    Ok(())
}

/// Cac user mang role (dung cho `Folder::members()`).
pub async fn users_with_role(role_name: &str) -> laravel::Result<Vec<User>> {
    let Some(role_id) = role_id_by_name(role_name).await? else {
        return Ok(Vec::new());
    };
    let user_ids: Vec<u64> = db::table("model_has_roles")
        .filter(col("role_id").eq(role_id) & col("model_type").eq(MODEL_TYPE))
        .pluck("model_id")
        .await?;
    if user_ids.is_empty() {
        return Ok(Vec::new());
    }
    let users = User::query()
        .filter(User::id.is_in(&user_ids))
        .order_by(User::id)
        .get()
        .await?;
    Ok(users)
}
