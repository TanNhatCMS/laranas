//! Storage_Disk cho medialibrary: ten `disk_<id>` trong `MEDIA_DISK` va trong dong
//! `media` tro toi o quan ly o `/admin/disks`; ten khac la disk framework.
use std::pin::Pin;

use laravel::config::Config;
use laravel::config::filesystems::Filesystems;
use laravel::db;
use laravel::model::Model;
use laravel::storage;
use spatie_medialibrary::{DefaultPathGenerator, DiskProvider, MediaLibrary, ResolvedDisk};

use crate::models::{File, StorageDisk, thumbnail_collection};
use crate::services::disk_registry::{ROLE_STORAGE, framework_disk, framework_disk_name, is_remote_driver};
use crate::services::file_disk;
use crate::services::storage::StorageError;

/// `MediaLibrary` cua ung dung (dang ky singleton trong `app.rs`).
pub fn library(config: &Config) -> MediaLibrary {
    let mut library = MediaLibrary::from_config(config);
    library
        .path_generator(DefaultPathGenerator { prefix: "media".into() })
        .disk_provider(StorageDisks)
        .register_collection(File::META.morph, thumbnail_collection());
    library
}

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

struct StorageDisks;

impl DiskProvider for StorageDisks {
    /// Dong media moi: o khong ghi duoc thumbnail thi dung `FILESYSTEM_DISK`.
    fn pin<'a>(&'a self, name: &'a str) -> BoxFuture<'a, spatie_medialibrary::Result<String>> {
        Box::pin(async move {
            let Some(id) = storage_disk_id(name) else {
                return Ok(name.to_owned());
            };
            if can_hold_media(id).await? {
                return Ok(name.to_owned());
            }
            tracing::warn!(
                disk = name,
                "storage disk cannot hold thumbnails, using FILESYSTEM_DISK"
            );
            Ok(default_name())
        })
    }

    fn resolve<'a>(&'a self, name: &'a str) -> BoxFuture<'a, spatie_medialibrary::Result<ResolvedDisk>> {
        Box::pin(async move { Ok(ResolvedDisk::new(open(name).await?)) })
    }
}

fn storage_disk_id(name: &str) -> Option<u64> {
    name.strip_prefix("disk_")?.parse().ok()
}

fn default_name() -> String {
    laravel::config().section::<Filesystems>().default.clone()
}

/// O tu xa khong co disk framework, o cache thi bi don: ca hai khong giu thumbnail.
async fn can_hold_media(id: u64) -> laravel::Result<bool> {
    let Some(disk) = StorageDisk::find(id).await? else {
        return Ok(false);
    };
    if is_remote_driver(&disk.driver) || disk.role != ROLE_STORAGE {
        return Ok(false);
    }
    match file_disk::ensure_can_store(&disk, 0).await {
        Ok(()) => Ok(true),
        Err(StorageError::Other(err)) => Err(err),
        Err(_) => Ok(false),
    }
}

/// Mo disk theo ten luu trong dong `media`.
pub async fn open(name: &str) -> laravel::Result<storage::Disk> {
    let Some(id) = storage_disk_id(name) else {
        return storage::disk(name);
    };
    let disk = StorageDisk::find(id)
        .await?
        .ok_or_else(|| laravel::Error::msg(format!("storage disk {name} does not exist")))?;
    if disk.health_status == "offline" {
        return Err(StorageError::Offline.into_laravel());
    }
    framework_disk(&disk)
}

/// Ten disk nhan thumbnail khi du lieu chuyen sang `disk`: Default_Disk la
/// `FILESYSTEM_DISK`, o tu xa khong giu thumbnail nen cung ve do.
pub fn name_for(disk: &StorageDisk) -> String {
    if disk.is_default || is_remote_driver(&disk.driver) {
        default_name()
    } else {
        framework_disk_name(disk.id)
    }
}

/// Hai ten ma dong `media` co the ghi cho `disk`: `disk_<id>`, va `FILESYSTEM_DISK` khi la Default_Disk.
fn saved_names(disk: &StorageDisk) -> (String, String) {
    let name = framework_disk_name(disk.id);
    let alias = if disk.is_default { default_name() } else { name.clone() };
    (name, alias)
}

/// Id cac dong `media` nam tren `disk`.
pub async fn media_on(disk: &StorageDisk) -> laravel::Result<Vec<i64>> {
    let (name, alias) = saved_names(disk);
    db::query!("SELECT id FROM media WHERE data ->> 'disk' IN ({name}, {alias}) ORDER BY id")
        .select()
        .await?
        .iter()
        .map(|row| row.try_get::<i64>("id"))
        .collect()
}

pub async fn media_count(disk: &StorageDisk) -> laravel::Result<i64> {
    let (name, alias) = saved_names(disk);
    Ok(
        db::query!("SELECT COUNT(*) FROM media WHERE data ->> 'disk' IN ({name}, {alias})")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}
