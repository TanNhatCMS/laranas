//! Thu muc goc tren mot o dia va thanh vien cua no (trang Quan ly o dia).
//!
//! Thu muc goc nam duoi Home va co Placement_Rule (`placement_rules.folder_id`)
//! tro toi o dia, nen moi tep trong thu muc (ke ca thu muc con) duoc luu len
//! o do (xem `placement::choose_disk`). Quyen thanh vien dung quy uoc
//! `Folder.{id}.{role}` nhu Shared drive.
use laravel::db;
use laravel::model::create;
use serde_json::{Value, json};

use crate::http::serialize;
use crate::models::{Folder, PlacementRule, ROLES, StorageDisk, User};
use crate::services::placement::{self, PlacementError};

#[derive(Debug, thiserror::Error)]
pub enum DiskFolderError {
    #[error("Không tìm thấy ổ đĩa.")]
    DiskNotFound,
    #[error("Thư mục không thuộc ổ đĩa này.")]
    FolderNotOnDisk,
    #[error("Không tìm thấy người dùng.")]
    UserNotFound,
    #[error("Tên thư mục không hợp lệ.")]
    InvalidName,
    #[error("Đã có thư mục cùng tên.")]
    NameTaken,
    #[error("Vai trò không hợp lệ.")]
    InvalidRole,
    #[error("Ổ đĩa đang tắt hoặc chỉ đọc, không thể tạo thư mục mới.")]
    DiskUnavailable,
    #[error("{0}")]
    Db(laravel::Error),
}

impl From<laravel::Error> for DiskFolderError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

impl From<PlacementError> for DiskFolderError {
    fn from(err: PlacementError) -> Self {
        match err {
            PlacementError::Db(err) => Self::Db(err),
            other => Self::Db(laravel::Error::msg(other.to_string())),
        }
    }
}

async fn find_disk(disk_id: u64) -> Result<StorageDisk, DiskFolderError> {
    StorageDisk::find(disk_id).await?.ok_or(DiskFolderError::DiskNotFound)
}

/// Thu muc con song cua `disk_id` co rule dat tep, theo id rule.
async fn rules_of(disk_id: u64) -> laravel::Result<Vec<PlacementRule>> {
    Ok(placement::list_rules()
        .await?
        .into_iter()
        .filter(|rule| rule.disk_id == disk_id && rule.folder_id.is_some())
        .collect())
}

/// Thu muc goc tren o dia `disk_id` kem thanh vien `{admin, editors, viewers}`.
pub async fn list(disk_id: u64) -> Result<Vec<Value>, DiskFolderError> {
    find_disk(disk_id).await?;
    let mut out = Vec::new();
    for rule in rules_of(disk_id).await? {
        let Some(folder) = Folder::find_alive(rule.folder_id.unwrap_or_default()).await? else {
            continue;
        };
        out.push(json!({
            "id": folder.id,
            "name": folder.name,
            "disk_id": disk_id,
            "rule_id": rule.id,
            "members": serialize::members_json(&folder.members().await?),
        }));
    }
    Ok(out)
}

async fn folder_on_disk(disk_id: u64, folder_id: u64) -> Result<Folder, DiskFolderError> {
    find_disk(disk_id).await?;
    let placed = rules_of(disk_id)
        .await?
        .iter()
        .any(|rule| rule.folder_id == Some(folder_id));
    if !placed {
        return Err(DiskFolderError::FolderNotOnDisk);
    }
    Folder::find_alive(folder_id)
        .await?
        .ok_or(DiskFolderError::FolderNotOnDisk)
}

/// Tao thu muc goc tren o dia: thu muc duoi Home, rule dat tep va admin la nguoi tao.
pub async fn create(disk_id: u64, name: &str, creator: &User) -> Result<Folder, DiskFolderError> {
    let disk = find_disk(disk_id).await?;
    if !disk.is_enabled || disk.read_only {
        return Err(DiskFolderError::DiskUnavailable);
    }
    create_root(disk_id, name, creator, "admin").await
}

/// Tao thu muc goc cua o dia va gan `role` cho `member`, khong xet o co ghi duoc khong
/// (index du lieu san co chay duoc ca tren o chi doc).
pub async fn create_root(disk_id: u64, name: &str, member: &User, role: &str) -> Result<Folder, DiskFolderError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 255 {
        return Err(DiskFolderError::InvalidName);
    }
    let parent_id = Folder::home_id().await?;
    let taken = Folder::query()
        .filter(Folder::deleted_at.is_null() & Folder::name.eq(name) & Folder::folder_id.eq(parent_id))
        .count()
        .await?;
    if taken > 0 {
        return Err(DiskFolderError::NameTaken);
    }
    let name = name.to_string();
    // Boxed: with laravel-rust 0.4 the permission calls make this future big enough to overflow
    // a test thread's stack in debug builds.
    let folder = Box::pin(db::transaction(async |_tx| {
        let folder: Folder = create!(Folder {
            name: name.clone(),
            folder_id: parent_id,
            permission: "create,read,update,delete".to_string(),
        })
        .await?;
        folder.init_authored_folder().await?;
        folder.assign_roles_to_user(member, role).await?;
        placement::store_rule(Some(folder.id), None, disk_id)
            .await
            .map_err(|err| laravel::Error::msg(err.to_string()))?;
        Ok(folder)
    }))
    .await?;
    Ok(folder)
}

/// Gan (hoac doi) vai tro cua user tren thu muc; `role = None` go user khoi thu muc.
pub async fn set_member(disk_id: u64, folder_id: u64, user_id: u64, role: Option<&str>) -> Result<(), DiskFolderError> {
    if let Some(role) = role
        && !ROLES.contains(&role)
    {
        return Err(DiskFolderError::InvalidRole);
    }
    let folder = folder_on_disk(disk_id, folder_id).await?;
    let user = User::find(user_id).await?.ok_or(DiskFolderError::UserNotFound)?;
    Ok(replace_role(&folder, &user, role).await?)
}

/// `role` thay cho moi vai tro user dang co tren cay thu muc; `None` go het.
pub async fn replace_role(folder: &Folder, user: &User, role: Option<&str>) -> laravel::Result<()> {
    Box::pin(db::transaction(async |_tx| {
        for other in ROLES {
            if Some(other) != role {
                folder.remove_roles_from_user(user, other).await?;
            }
        }
        if let Some(role) = role {
            folder.assign_roles_to_user(user, role).await?;
        }
        Ok(())
    }))
    .await
}
