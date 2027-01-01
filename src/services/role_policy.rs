//! Vai tro toan cuc (member/manager/admin) suy ra tu `permissions::role_names`,
//! khong co cot `users.role` va khong cache (Req 17.1, 17.3, 17.12, 17.15).
use std::collections::HashSet;

use laravel::db;
use serde::Serialize;

use crate::services::access_grants::{self, Relation};
use crate::services::permissions;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalRole {
    Member,
    Manager,
    Admin,
}

impl GlobalRole {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "member" => Some(Self::Member),
            "manager" => Some(Self::Manager),
            "admin" => Some(Self::Admin),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Manager => "manager",
            Self::Admin => "admin",
        }
    }
}

pub struct RolePolicy;

impl RolePolicy {
    /// Mot lan `role_names` thay vi hai lan `has_role`: chay moi request.
    pub async fn role_of(user_id: u64) -> laravel::Result<GlobalRole> {
        let names = permissions::role_names(user_id).await?;
        Ok(Self::from_role_names(&names))
    }

    pub fn from_role_names(names: &[String]) -> GlobalRole {
        if names.iter().any(|n| n == "admin") {
            GlobalRole::Admin
        } else if names.iter().any(|n| n == "manager") {
            GlobalRole::Manager
        } else {
            GlobalRole::Member
        }
    }

    /// Shared drive ma user la `admin` cua folder goc (bo drive co goc trong thung rac).
    pub async fn managed_drive_ids(user_id: u64) -> laravel::Result<HashSet<u64>> {
        let admin_folders = admin_folder_ids(user_id).await?;
        if admin_folders.is_empty() {
            return Ok(HashSet::new());
        }
        let rows = db::query!(
            "SELECT d.id AS id, d.root_folder_id AS root_folder_id FROM shared_drives d \
             JOIN folders f ON f.id = d.root_folder_id WHERE f.deleted_at IS NULL"
        )
        .select()
        .await?;
        let mut ids = HashSet::new();
        for row in &rows {
            let root: u64 = row.try_get("root_folder_id")?;
            if admin_folders.contains(&root) {
                ids.insert(row.try_get("id")?);
            }
        }
        Ok(ids)
    }

    /// Manager_Scope cho Disk_Assignment: drive quan ly + folder user la `admin`.
    pub async fn managed_assignment_ids(user_id: u64) -> laravel::Result<HashSet<u64>> {
        let mut ids = Self::managed_drive_ids(user_id).await?;
        ids.extend(admin_folder_ids(user_id).await?);
        Ok(ids)
    }
}

/// Thu muc user la `admin`, cap thang hoac ke thua.
async fn admin_folder_ids(user_id: u64) -> laravel::Result<HashSet<u64>> {
    Ok(access_grants::folder_relations(user_id)
        .await?
        .into_iter()
        .filter(|(_, relation)| *relation == Relation::Admin)
        .map(|(folder_id, _)| folder_id)
        .collect())
}
