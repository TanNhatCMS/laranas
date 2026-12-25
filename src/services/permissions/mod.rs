//! Phan quyen (Requirement 21): moi ham goi thang `library` (spatie_permission).

#[doc(hidden)]
pub mod library;

use std::collections::HashSet;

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

/// Tat ca ten role cua user (vd `admin`, `Folder.3.admin`).
pub async fn role_names(user_id: u64) -> laravel::Result<Vec<String>> {
    library::role_names(user_id).await
}

/// Ten role cua user kem `created_at` cua dong pivot.
pub async fn roles_with_created_at(user_id: u64) -> laravel::Result<Vec<(String, Option<laravel::time::Timestamp>)>> {
    library::roles_with_created_at(user_id).await
}

pub async fn has_role(user_id: u64, role: &str) -> laravel::Result<bool> {
    library::has_role(user_id, role).await
}

/// Spatie `can()`: quyen truc tiep hoac qua bat ky role nao cua user.
pub async fn has_permission(user_id: u64, permission: &str) -> laravel::Result<bool> {
    library::has_permission(user_id, permission).await
}

/// Bo 4 quyen cua user tren mot folder (admin toan cuc luon pass het).
pub async fn folder_permissions(user_id: u64, folder_id: u64) -> laravel::Result<FolderPermissions> {
    library::folder_permissions(user_id, folder_id).await
}

pub async fn role_id_by_name(name: &str) -> laravel::Result<Option<u64>> {
    library::role_id_by_name(name).await
}

pub async fn permission_id_by_name(name: &str) -> laravel::Result<Option<u64>> {
    library::permission_id_by_name(name).await
}

/// Tao role neu chua co, tra id.
pub async fn ensure_role(name: &str) -> laravel::Result<u64> {
    library::ensure_role(name).await
}

/// Tao permission neu chua co, tra id.
pub async fn ensure_permission(name: &str) -> laravel::Result<u64> {
    library::ensure_permission(name).await
}

/// Gan permission cho role (bo qua neu da co).
pub async fn give_permission_to_role(role_id: u64, permission_id: u64) -> laravel::Result<()> {
    library::give_permission_to_role(role_id, permission_id).await
}

/// Gan role cho user (bo qua neu da co).
pub async fn assign_role(user_id: u64, role_name: &str) -> laravel::Result<()> {
    library::assign_role(user_id, role_name).await
}

/// Go role khoi user (khong doi neu khong co).
pub async fn remove_role(user_id: u64, role_name: &str) -> laravel::Result<()> {
    library::remove_role(user_id, role_name).await
}

/// ID cac user mang role toan cuc.
pub async fn user_ids_with_role(name: &str) -> laravel::Result<HashSet<u64>> {
    library::user_ids_with_role(name).await
}

/// ID cac user mang it nhat mot trong cac role, bang mot truy van.
pub async fn user_ids_with_any_role(names: &[String]) -> laravel::Result<HashSet<u64>> {
    library::user_ids_with_any_role(names).await
}

/// So user mang role.
pub async fn count_users_with_role(name: &str) -> laravel::Result<u64> {
    library::count_users_with_role(name).await
}

/// Cac user mang role (dung cho `Folder::members()`).
pub async fn users_with_role(role_name: &str) -> laravel::Result<Vec<User>> {
    library::users_with_role(role_name).await
}
