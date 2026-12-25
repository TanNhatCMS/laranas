//! Vai tro toan cuc (member/manager/admin) suy ra tu `permissions::role_names`,
//! khong co cot `users.role` va khong cache (Req 17.1, 17.3, 17.12, 17.15).
use std::collections::HashSet;

use laravel::db;
use serde::Serialize;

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

    /// Shared drive ma user giu `Folder.{root}.admin` tren folder goc (bo drive co goc trong thung rac).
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

    /// Manager_Scope cho Disk_Assignment: drive quan ly + folder user giu
    /// `Folder.{id}.admin` truc tiep.
    pub async fn managed_assignment_ids(user_id: u64) -> laravel::Result<HashSet<u64>> {
        let mut ids = Self::managed_drive_ids(user_id).await?;
        ids.extend(admin_folder_ids(user_id).await?);
        Ok(ids)
    }
}

/// Folder id tu cac role `Folder.{id}.admin` (cung cach tach nhu `folder_role_ids`).
async fn admin_folder_ids(user_id: u64) -> laravel::Result<HashSet<u64>> {
    let names = permissions::role_names(user_id).await?;
    Ok(names
        .iter()
        .filter_map(|role| {
            let parts: Vec<&str> = role.split('.').collect();
            if parts.len() < 3 || parts[0] != "Folder" || parts[2] != "admin" {
                return None;
            }
            parts[1].parse::<u64>().ok()
        })
        .collect())
}
