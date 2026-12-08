//! Chon Storage_Disk cho file moi (Req 4.3-4.5).
//! Thu tu uu tien: rule theo folder goc > rule theo Shared_Drive > Default_Disk.

use laravel::db;
use laravel::model::create;

use crate::models::{Folder, PlacementRule, StorageDisk};
use crate::services::shared_drives::SharedDriveService;

/// Folder Home, cha cua moi folder goc (xem `shared_drives`).
const HOME_FOLDER_ID: u64 = 1;

/// Gioi han so cap khi leo cay, de khong lap vo han neu du lieu bi vong.
const MAX_DEPTH: usize = 10_000;

/// Phan thuan cua `choose_disk`: tra `disk_id` cua rule khop.
/// Rule theo `root_folder_id` thang rule theo `shared_drive_id`. Khi nhieu
/// rule cung khoa, rule dung truoc trong `rules` thang.
pub fn match_rule(rules: &[PlacementRule], root_folder_id: Option<u64>, shared_drive_id: Option<u64>) -> Option<u64> {
    match_keys(
        rules.iter().map(|r| (r.folder_id, r.shared_drive_id, r.disk_id)),
        root_folder_id,
        shared_drive_id,
    )
}

/// Loi cua `match_rule` tren bo ba `(folder_id, shared_drive_id, disk_id)`.
fn match_keys(
    rules: impl Iterator<Item = (Option<u64>, Option<u64>, u64)> + Clone,
    root_folder_id: Option<u64>,
    shared_drive_id: Option<u64>,
) -> Option<u64> {
    let by_folder = root_folder_id.and_then(|root| {
        rules
            .clone()
            .find(|(folder, _, _)| *folder == Some(root))
            .map(|(_, _, disk)| disk)
    });
    by_folder.or_else(|| {
        shared_drive_id.and_then(|drive| {
            rules
                .clone()
                .find(|(_, d, _)| *d == Some(drive))
                .map(|(_, _, disk)| disk)
        })
    })
}
/// Folder goc cua `folder_id`: folder tren duong di len co cha la Home
/// (hoac khong co cha). `None` khi folder khong ton tai.
async fn root_folder_of(folder_id: u64) -> laravel::Result<Option<u64>> {
    let mut current = folder_id;
    for _ in 0..MAX_DEPTH {
        let Some(folder) = Folder::find_with_trashed(current).await? else {
            return Ok((current != folder_id).then_some(current));
        };
        match folder.folder_id {
            Some(parent) if parent != HOME_FOLDER_ID && parent != current => current = parent,
            _ => return Ok(Some(current)),
        }
    }
    Err(laravel::Error::msg("Cây thư mục quá sâu hoặc bị vòng."))
}

async fn default_disk() -> laravel::Result<StorageDisk> {
    StorageDisk::query()
        .filter(StorageDisk::is_default.eq(true))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("Không tìm thấy ổ đĩa mặc định."))
}

/// Chon disk cho file moi trong `folder_id`. Roi ve Default_Disk khi khong co
/// rule khop hoac disk cua rule da bi xoa.
pub async fn choose_disk(folder_id: u64) -> laravel::Result<StorageDisk> {
    let root = root_folder_of(folder_id).await?;
    let drive = match root {
        Some(root_id) => {
            db::query!("SELECT id FROM shared_drives WHERE root_folder_id = {root_id}")
                .scalar::<u64>()
                .await?
        }
        None => None,
    };
    let rules = PlacementRule::query().order_by(PlacementRule::id).get().await?;
    if let Some(disk_id) = match_rule(&rules, root, drive)
        && let Some(disk) = StorageDisk::find(disk_id).await?
    {
        return Ok(disk);
    }
    default_disk().await
}

#[derive(Debug, thiserror::Error)]
pub enum PlacementError {
    #[error("Quy tắc phải có đúng một trong folder_id hoặc shared_drive_id.")]
    InvalidTarget,
    #[error("Không tìm thấy ổ đĩa.")]
    DiskNotFound,
    #[error("Không tìm thấy thư mục.")]
    FolderNotFound,
    #[error("Không tìm thấy Shared drive.")]
    DriveNotFound,
    #[error("Không tìm thấy quy tắc đặt tệp.")]
    NotFound,
    #[error("Đã có quy tắc đặt tệp cho đích này.")]
    Duplicate,
    #[error("{0}")]
    Db(laravel::Error),
}

impl From<laravel::Error> for PlacementError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

pub async fn list_rules() -> laravel::Result<Vec<PlacementRule>> {
    PlacementRule::query().order_by(PlacementRule::id).get().await
}

/// Tao rule: dung mot trong `folder_id` / `shared_drive_id`, disk va dich phai ton tai.
pub async fn store_rule(
    folder_id: Option<u64>,
    shared_drive_id: Option<u64>,
    disk_id: u64,
) -> Result<PlacementRule, PlacementError> {
    if folder_id.is_some() == shared_drive_id.is_some() {
        return Err(PlacementError::InvalidTarget);
    }
    if StorageDisk::find(disk_id).await?.is_none() {
        return Err(PlacementError::DiskNotFound);
    }
    let duplicate = match (folder_id, shared_drive_id) {
        (Some(folder), _) => {
            if Folder::find(folder).await?.is_none() {
                return Err(PlacementError::FolderNotFound);
            }
            db::query!("SELECT COUNT(*) FROM placement_rules WHERE folder_id = {folder}")
                .scalar::<i64>()
                .await?
        }
        (None, Some(drive)) => {
            if SharedDriveService::find(drive).await?.is_none() {
                return Err(PlacementError::DriveNotFound);
            }
            db::query!("SELECT COUNT(*) FROM placement_rules WHERE shared_drive_id = {drive}")
                .scalar::<i64>()
                .await?
        }
        (None, None) => None,
    };
    if duplicate.unwrap_or(0) > 0 {
        return Err(PlacementError::Duplicate);
    }
    Ok(create!(PlacementRule {
        folder_id: folder_id,
        shared_drive_id: shared_drive_id,
        disk_id: disk_id,
    })
    .await?)
}

pub async fn destroy_rule(id: u64) -> Result<(), PlacementError> {
    if PlacementRule::find(id).await?.is_none() {
        return Err(PlacementError::NotFound);
    }
    db::query!("DELETE FROM placement_rules WHERE id = {id}")
        .update()
        .await?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/services/placement.rs"]
mod tests;
