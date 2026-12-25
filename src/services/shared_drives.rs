//! Shared drive (Req 14.1-14.3).
//!
//! - Drive co mot folder goc rieng (`shared_drives.root_folder_id`), tao duoi
//!   folder Home (`Folder::home`). Quyen thanh vien dung quy uoc `Folder.{id}.{role}`
//!   tren folder goc va lan xuong cay (Folder::assign_roles_to_user).
//! - Noi dung thuoc ve drive, khong thuoc thanh vien: go thanh vien chi go
//!   role (file giu nguyen); xoa user goi `detach_user` truoc de chuyen
//!   `files.user_id` / `file_versions.created_by` / `shared_drives.created_by`
//!   sang "custodian" (khong bi cascade xoa).
//! - Quota tinh cho drive (bang `shared_drive_quotas`), xem `QuotaService`.
use std::collections::HashSet;

use laravel::db::{self, Driver};
use laravel::model::create;
use serde_json::{Value, json};

use crate::models::{Folder, ROLES, User};
use crate::services::permissions;
use crate::services::quota::QuotaService;

#[derive(Debug, Clone)]
pub struct SharedDrive {
    pub id: u64,
    pub name: String,
    pub root_folder_id: u64,
    pub created_by: u64,
}

impl SharedDrive {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "root_folder_id": self.root_folder_id,
            "created_by": self.created_by,
        })
    }
}

#[derive(Debug)]
pub enum DriveError {
    DriveNotFound,
    UserNotFound,
    InvalidName,
    InvalidRole,
    NameTaken,
    /// Manager da tao du so drive cho phep.
    LimitReached(i64),
    AlreadyMember,
    NotMember,
    /// Khong con admin nao khac de nhan file cua user bi xoa.
    NoCustodian,
    Db(laravel::Error),
}

impl From<laravel::Error> for DriveError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

pub struct SharedDriveService;

fn row_to_drive(row: &db::Row) -> laravel::Result<SharedDrive> {
    Ok(SharedDrive {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        root_folder_id: row.try_get("root_folder_id")?,
        created_by: row.try_get("created_by")?,
    })
}

impl SharedDriveService {
    pub async fn find(drive_id: u64) -> laravel::Result<Option<SharedDrive>> {
        let row = db::query!("SELECT id, name, root_folder_id, created_by FROM shared_drives WHERE id = {drive_id}")
            .select_one()
            .await?;
        row.as_ref().map(row_to_drive).transpose()
    }

    pub async fn list() -> laravel::Result<Vec<SharedDrive>> {
        let rows = db::query!("SELECT id, name, root_folder_id, created_by FROM shared_drives ORDER BY id")
            .select()
            .await?;
        rows.iter().map(row_to_drive).collect()
    }

    /// Tao drive + folder goc thuoc drive (Req 14.1). `created_by` nhan role
    /// admin tren folder goc.
    pub async fn create(name: &str, created_by: &User) -> Result<SharedDrive, DriveError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 255 {
            return Err(DriveError::InvalidName);
        }
        let parent_id = Folder::home_id().await?;
        // Ke ca folder trong thung rac: unique `(folder_id, name)` tinh ca chung.
        let taken = Folder::query()
            .filter(Folder::name.eq(name) & Folder::folder_id.eq(parent_id))
            .count()
            .await?;
        if taken > 0 {
            return Err(DriveError::NameTaken);
        }
        let name_owned = name.to_string();
        let creator_id = created_by.id;
        let drive_id = db::transaction(async |_tx| {
            let root: Folder = create!(Folder {
                name: name_owned.clone(),
                folder_id: parent_id,
                permission: "create,read,update,delete".to_string(),
            })
            .await?;
            root.init_authored_folder().await?;
            root.assign_roles_to_user(created_by, "admin").await?;
            let root_id = root.id;
            db::query!(
                "INSERT INTO shared_drives (name, root_folder_id, created_by, created_at, updated_at) \
                 VALUES ({name_owned}, {root_id}, {creator_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
            )
            .insert()
            .await?;
            let id = db::query!("SELECT id FROM shared_drives WHERE root_folder_id = {root_id}")
                .scalar::<u64>()
                .await?
                .unwrap_or(0);
            QuotaService::ensure_drive_row(id).await?;
            Ok(id)
        })
        .await?;
        Self::find(drive_id).await?.ok_or(DriveError::DriveNotFound)
    }

    /// So drive user da tu tao, ke ca drive trong thung rac.
    pub async fn created_count(user_id: u64) -> laravel::Result<i64> {
        Ok(
            db::query!("SELECT COUNT(*) FROM shared_drives WHERE created_by = {user_id}")
                .scalar::<i64>()
                .await?
                .unwrap_or(0),
        )
    }

    /// Manager tu tao drive: dem va tao duoi mot khoa, nen cac yeu cau dong thoi khong vuot `max`.
    pub async fn create_limited(
        name: &str,
        manager: &User,
        max: i64,
        quota_bytes: i64,
    ) -> Result<SharedDrive, DriveError> {
        db::transaction(async |tx| {
            if tx.driver() == Driver::Postgres {
                db::query!("SELECT pg_advisory_xact_lock(5494490482400085327)")
                    .select()
                    .await?;
            }
            if Self::created_count(manager.id).await? >= max {
                return Ok(Err(DriveError::LimitReached(max)));
            }
            let drive = match Self::create(name, manager).await {
                Ok(drive) => drive,
                Err(DriveError::Db(err)) => return Err(err),
                Err(err) => return Ok(Err(err)),
            };
            QuotaService::set_drive_quota(drive.id, quota_bytes).await?;
            Ok(Ok(drive))
        })
        .await?
    }

    /// Cay cua `folder_id` (gom ca chinh no) co folder goc cua mot drive.
    pub async fn tree_holds_drive_root(folder_id: u64) -> laravel::Result<bool> {
        let tree = QuotaService::tree_folder_ids(folder_id).await?;
        Ok(Self::list()
            .await?
            .iter()
            .any(|drive| tree.contains(&drive.root_folder_id)))
    }

    async fn root_of(drive_id: u64) -> Result<(SharedDrive, Folder), DriveError> {
        let drive = Self::find(drive_id).await?.ok_or(DriveError::DriveNotFound)?;
        let root = Folder::find_with_trashed(drive.root_folder_id)
            .await?
            .ok_or(DriveError::DriveNotFound)?;
        Ok((drive, root))
    }

    /// Role hien tai cua user tren folder goc drive.
    pub async fn member_role(root: &Folder, user: &User) -> laravel::Result<Option<&'static str>> {
        for role in ROLES {
            if root.has_role(user, role).await? {
                return Ok(Some(role));
            }
        }
        Ok(None)
    }

    /// Thanh vien `{admin, editors, viewers}` cua folder goc.
    pub async fn members(drive_id: u64) -> Result<crate::models::Members, DriveError> {
        let (_, root) = Self::root_of(drive_id).await?;
        Ok(root.members().await?)
    }

    /// Thanh vien `user_id` va role hien tai cua ho tren folder goc.
    pub async fn member(drive_id: u64, user_id: u64) -> Result<(User, &'static str), DriveError> {
        let (_, root) = Self::root_of(drive_id).await?;
        let user = User::find(user_id).await?.ok_or(DriveError::UserNotFound)?;
        let role = Self::member_role(&root, &user).await?.ok_or(DriveError::NotMember)?;
        Ok((user, role))
    }

    /// Nguoi giu role `admin` tren folder goc cua it nhat mot drive.
    pub async fn drive_admin_ids() -> laravel::Result<HashSet<u64>> {
        let roles: Vec<String> = Self::list()
            .await?
            .iter()
            .map(|drive| format!("Folder.{}.admin", drive.root_folder_id))
            .collect();
        permissions::user_ids_with_any_role(&roles).await
    }

    /// Them thanh vien voi mot role (de quy xuong cay folder cua drive).
    pub async fn add_member(drive_id: u64, user_id: u64, role: &str) -> Result<(), DriveError> {
        if !ROLES.contains(&role) {
            return Err(DriveError::InvalidRole);
        }
        let (_, root) = Self::root_of(drive_id).await?;
        let user = User::find(user_id).await?.ok_or(DriveError::UserNotFound)?;
        if Self::member_role(&root, &user).await?.is_some() {
            return Err(DriveError::AlreadyMember);
        }
        root.assign_roles_to_user(&user, role).await?;
        Ok(())
    }

    /// Doi role thanh vien: go moi role cu, gan role moi (khac role cu thi moi doi).
    pub async fn change_role(drive_id: u64, user_id: u64, role: &str) -> Result<(), DriveError> {
        if !ROLES.contains(&role) {
            return Err(DriveError::InvalidRole);
        }
        let (_, root) = Self::root_of(drive_id).await?;
        let user = User::find(user_id).await?.ok_or(DriveError::UserNotFound)?;
        if Self::member_role(&root, &user).await?.is_none() {
            return Err(DriveError::NotMember);
        }
        db::transaction(async |_tx| {
            for other in ROLES {
                if other != role {
                    root.remove_roles_from_user(&user, other).await?;
                }
            }
            root.assign_roles_to_user(&user, role).await
        })
        .await?;
        Ok(())
    }

    /// Go thanh vien (Req 14.2): chi go role, KHONG dong den file.
    pub async fn remove_member(drive_id: u64, user_id: u64) -> Result<(), DriveError> {
        let (_, root) = Self::root_of(drive_id).await?;
        let user = User::find(user_id).await?.ok_or(DriveError::UserNotFound)?;
        if Self::member_role(&root, &user).await?.is_none() {
            return Err(DriveError::NotMember);
        }
        db::transaction(async |_tx| {
            for role in ROLES {
                root.remove_roles_from_user(&user, role).await?;
            }
            Ok(())
        })
        .await?;
        Ok(())
    }

    /// Goi TRUOC khi xoa user (Req 14.2): chuyen noi dung user da dua vao cac
    /// drive cho custodian de cascade xoa user khong xoa file cua drive.
    /// Custodian = admin toan cuc khac user (uu tien nguoi tao drive).
    pub async fn detach_user(user_id: u64) -> Result<(), DriveError> {
        let drives = Self::list().await?;
        if drives.is_empty() {
            return Ok(());
        }
        let admins = permissions::users_with_role("admin").await?;
        let fallback = admins.iter().map(|u| u.id).find(|id| *id != user_id);
        for drive in drives {
            let custodian = if drive.created_by != user_id {
                drive.created_by
            } else {
                fallback.ok_or(DriveError::NoCustodian)?
            };
            let folder_ids = QuotaService::tree_folder_ids(drive.root_folder_id).await?;
            db::transaction(async |_tx| {
                for folder_id in &folder_ids {
                    db::query!(
                        "UPDATE files SET user_id = {custodian} WHERE folder_id = {folder_id} AND user_id = {user_id}"
                    )
                    .update()
                    .await?;
                    db::query!(
                        "UPDATE file_versions SET created_by = {custodian} WHERE created_by = {user_id} \
                         AND file_id IN (SELECT id FROM files WHERE folder_id = {folder_id})"
                    )
                    .update()
                    .await?;
                }
                if drive.created_by == user_id {
                    let id = drive.id;
                    db::query!("UPDATE shared_drives SET created_by = {custodian} WHERE id = {id}")
                        .update()
                        .await?;
                }
                Ok(())
            })
            .await?;
        }
        Ok(())
    }

    /// Quota + usage cua drive.
    pub async fn usage(drive_id: u64) -> Result<crate::services::quota::Usage, DriveError> {
        Self::find(drive_id).await?.ok_or(DriveError::DriveNotFound)?;
        Ok(QuotaService::drive_usage(drive_id).await?)
    }

    pub async fn set_quota(drive_id: u64, quota_bytes: i64) -> Result<(), DriveError> {
        Self::find(drive_id).await?.ok_or(DriveError::DriveNotFound)?;
        QuotaService::set_drive_quota(drive_id, quota_bytes).await?;
        Ok(())
    }
}
