//! Vai tro va quyen he thong (Requirement 21): moi ham goi thang `library` (spatie_permission).
//! Quyen tren thu muc va tep khong nam o day ma o `services::access_grants`.

#[doc(hidden)]
pub mod library;

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::models::User;

/// Gia tri `model_type` spatie luu cho User (giong het ban PHP goc de du
/// lieu cu van khop: `App\Models\User`).
pub const MODEL_TYPE: &str = "App\\Models\\User";
/// Guard spatie dung trong DB goc (JWT guard `api`).
pub const GUARD: &str = "api";

/// Tat ca ten role toan cuc cua user (vd `admin`). Quyen thu muc va tep: `services::access_grants`.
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

#[derive(Debug, Clone, Serialize)]
pub struct PermissionRef {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RoleSummary {
    pub id: u64,
    pub name: String,
    pub guard_name: String,
    pub users_count: u64,
    pub permissions: Vec<PermissionRef>,
    pub created_at: Option<laravel::time::Timestamp>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PermissionSummary {
    pub id: u64,
    pub name: String,
    pub guard_name: String,
    pub roles_count: u64,
    pub users_count: u64,
    pub roles: Vec<PermissionRef>,
    pub created_at: Option<laravel::time::Timestamp>,
}

/// Vai tro he thong va tuy chinh; khong gom role thu muc (`Folder.*`).
pub async fn list_roles(search: Option<&str>) -> laravel::Result<Vec<RoleSummary>> {
    library::list_roles(search).await
}

/// Quyen he thong; khong gom quyen thu muc (`Folder.*`).
pub async fn list_permissions(search: Option<&str>) -> laravel::Result<Vec<PermissionSummary>> {
    library::list_permissions(search).await
}

pub async fn find_role_name(id: u64) -> laravel::Result<Option<String>> {
    library::find_role_name(id).await
}

pub async fn find_permission_name(id: u64) -> laravel::Result<Option<String>> {
    library::find_permission_name(id).await
}

/// Ten cua cac permission (guard `api`) theo id; id khong ton tai thi khong co trong ket qua.
pub async fn permission_names(ids: &[u64]) -> laravel::Result<HashMap<u64, String>> {
    library::permission_names(ids).await
}

pub async fn create_role(name: &str) -> laravel::Result<u64> {
    library::create_role(name).await
}

pub async fn rename_role(id: u64, name: &str) -> laravel::Result<()> {
    library::rename_role(id, name).await
}

pub async fn delete_role(id: u64) -> laravel::Result<()> {
    library::delete_role(id).await
}

pub async fn sync_role_permissions(role_id: u64, permission_ids: &[u64]) -> laravel::Result<()> {
    library::sync_role_permissions(role_id, permission_ids).await
}

pub async fn delete_permission(id: u64) -> laravel::Result<()> {
    library::delete_permission(id).await
}

/// Tên các vai trò và quyền theo id, cho nhật ký: `{roles, permissions}`.
pub async fn access_names(role_ids: &[u64], permission_ids: &[u64]) -> laravel::Result<serde_json::Value> {
    library::access_names(role_ids, permission_ids).await
}

/// Phần thay đổi vai trò tùy chỉnh và quyền gán thêm của một user (id role, id permission).
#[derive(Debug, Default)]
pub struct UserAccessChange {
    pub add_roles: Vec<u64>,
    pub remove_roles: Vec<u64>,
    pub add_permissions: Vec<u64>,
    pub remove_permissions: Vec<u64>,
}

/// Cac quyen trong `names` ma user co, truc tiep hoac qua role; bo phan da het han
/// (`services::access_expirations`).
pub async fn granted_among(user_id: u64, names: &[String]) -> laravel::Result<Vec<String>> {
    library::granted_among(user_id, names).await
}

/// Vai tro tuy chinh con han cua tung user (bo admin/manager/member va `Folder.*`).
pub async fn custom_roles_of(user_ids: &[u64]) -> laravel::Result<HashMap<u64, Vec<PermissionRef>>> {
    library::custom_roles_of(user_ids).await
}

/// Quyen gan thang cho user, khong gom quyen qua role.
pub async fn direct_permissions(user_id: u64) -> laravel::Result<Vec<PermissionRef>> {
    library::direct_permissions(user_id).await
}

/// Them/go dung cac role va permission duoc neu, trong mot transaction.
pub async fn change_user_access(user_id: u64, change: &UserAccessChange) -> laravel::Result<()> {
    library::change_user_access(user_id, change).await
}
