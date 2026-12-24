//! Thao tac luu tru theo disk cua file (Req 3.8, 4.3, 4.8, 4.9, 4.10, 7.5).
//! `disk_id = NULL` la Default_Disk va chay nhu truoc khi co nhieu disk.

use laravel::http::UploadedFile;
use laravel::storage::{self, Bytes};

use crate::http::respond;
use crate::models::{File, StorageDisk};
use crate::services::disk_registry::{self, DiskHandle, DiskRegistry, is_remote_driver};
use crate::services::storage::{self as storage_service, StorageError};
use crate::services::{disk_usage, placement, remote_disk};

const READ_LIMIT: u64 = 64 * 1024 * 1024;

/// Ket qua ghi mot file moi len disk duoc chon boi `placement`.
pub struct Placed {
    /// `None` khi disk duoc chon la Default_Disk (luu `files.disk_id = NULL`).
    pub disk_id: Option<u64>,
    pub stored_name: String,
    pub path: String,
}

/// Disk cua `disk_id` (`None` = Default_Disk). Disk `offline` tra `Offline`; o tu xa doc/ghi qua cache.
pub async fn disk_for(disk_id: Option<u64>) -> Result<DiskHandle, StorageError> {
    let Some(id) = disk_id else {
        return Ok(DiskHandle::Framework(storage::default_disk()?));
    };
    let disk = DiskRegistry::find(id)
        .await
        .map_err(|e| StorageError::Other(laravel::Error::msg(e.to_string())))?;
    if disk.health_status == "offline" {
        return Err(StorageError::Offline);
    }
    if disk.is_default {
        return Ok(DiskHandle::Framework(storage::default_disk()?));
    }
    disk_registry::open_disk(&disk).await
}

/// The disk is marked read-only (`None` = Default_Disk): LaraNAS must not change or delete what is on it.
pub async fn is_read_only(disk_id: Option<u64>) -> laravel::Result<bool> {
    let query = match disk_id {
        Some(id) => StorageDisk::query().filter(StorageDisk::id.eq(id)),
        None => StorageDisk::query().filter(StorageDisk::is_default.eq(true)),
    };
    Ok(query.first().await?.is_some_and(|disk| disk.read_only))
}

fn is_not_found(err: &laravel::Error) -> bool {
    err.type_name().ends_with("NotFound")
}

/// Disk cua file khong `offline` (kiem tra truoc khi xoa hang DB de khong mo coi object).
pub async fn ensure_online(file: &File) -> Result<(), StorageError> {
    disk_for(file.disk_id).await.map(|_| ())
}

/// Doc toan bo object tren dung disk (gioi han 64 MiB).
pub async fn get(disk_id: Option<u64>, path: &str) -> Result<Bytes, StorageError> {
    Ok(disk_for(disk_id).await?.get_with_limit(path, READ_LIMIT).await?)
}

pub async fn put(disk_id: Option<u64>, path: &str, bytes: Bytes) -> Result<(), StorageError> {
    Ok(disk_for(disk_id).await?.put(path, bytes).await?)
}

/// Xoa object tren dung disk; bo qua loi "khong co file".
pub async fn delete(disk_id: Option<u64>, path: &str) -> laravel::Result<()> {
    let disk = disk_for(disk_id).await.map_err(StorageError::into_laravel)?;
    match disk.delete(path).await {
        Ok(()) => Ok(()),
        Err(err) if is_not_found(&err) => Ok(()),
        Err(err) => Err(err),
    }
}

/// Kiem tra disk ghi duoc `size` byte (cung quy tac `store_bytes_on_disk`),
/// cho luong ghi theo stream khong qua bo nho.
pub async fn ensure_can_store(disk: &StorageDisk, size: u64) -> Result<(), StorageError> {
    if !disk.is_enabled || disk.read_only || disk.health_status == "offline" {
        return Err(StorageError::Unavailable);
    }
    if disk.driver == "local"
        && let Some(free) = disk_usage::usage(disk).await?.free
        && size > free
    {
        return Err(StorageError::InsufficientSpace { free });
    }
    storage_service::check_limits(disk, size).await?;
    if is_remote_driver(&disk.driver) {
        remote_disk::ensure_upload_room(size).await?;
    }
    Ok(())
}

fn split_name(name: &str) -> (String, Option<String>) {
    match name.rfind('.') {
        Some(idx) if idx > 0 => (name[..idx].to_string(), Some(name[idx + 1..].to_string())),
        _ => (name.to_string(), None),
    }
}

/// `path` da la `files.path` cua file thuoc disk khac `disk`.
async fn used_on_other_disk(disk: &StorageDisk, path: String) -> laravel::Result<bool> {
    let rows = File::query().filter(File::path.eq(path)).get().await?;
    Ok(rows.iter().any(|f| match f.disk_id {
        Some(id) => id != disk.id,
        None => !disk.is_default,
    }))
}

/// Ten luu tru chua dung tren `disk` va khong trung `files.path` cua disk
/// khac (`/view` va `getfile` tra file theo duong dan nen phai duy nhat).
pub async fn unique_name_on(disk: &StorageDisk, original: &str) -> laravel::Result<String> {
    let framework = disk_registry::open_disk(disk)
        .await
        .map_err(StorageError::into_laravel)?;
    let (base, ext) = split_name(original);
    let mut name = original.to_string();
    let mut counter = 1;
    loop {
        let path = format!("files/{name}");
        if !framework.exists(&path).await? && !used_on_other_disk(disk, path).await? {
            return Ok(name);
        }
        name = match &ext {
            Some(ext) => format!("{base}({counter}).{ext}"),
            None => format!("{base}({counter})"),
        };
        counter += 1;
    }
}

/// Dich cua mot file moi: disk, ten luu tru va `files.disk_id` can ghi.
/// Default_Disk dung duong cu (`FILESYSTEM_DISK`, `disk_id = NULL`).
pub struct Target {
    pub disk_id: Option<u64>,
    pub disk: DiskHandle,
    pub stored_name: String,
}

/// Chon disk theo Placement_Rule cua `folder_id`, kiem tra ghi duoc `size`
/// byte va dat ten luu tru (dung cho luong ghi theo stream).
pub async fn choose_target(folder_id: u64, size: u64, original: &str) -> Result<Target, StorageError> {
    let row = placement::choose_disk(folder_id).await?;
    if row.is_default {
        if !row.is_enabled || row.read_only || row.health_status == "offline" {
            return Err(StorageError::Unavailable);
        }
        storage_service::check_limits(&row, size).await?;
        return Ok(Target {
            disk_id: None,
            disk: DiskHandle::Framework(storage::default_disk()?),
            stored_name: storage_service::unique_name(original).await?,
        });
    }
    ensure_can_store(&row, size).await?;
    Ok(Target {
        disk_id: Some(row.id),
        disk: disk_registry::open_disk(&row).await?,
        stored_name: unique_name_on(&row, original).await?,
    })
}

/// Chon disk theo Placement_Rule cua `folder_id` roi ghi `upload` len do.
pub async fn store_new_upload(folder_id: u64, upload: &UploadedFile, original: &str) -> Result<Placed, StorageError> {
    let row = placement::choose_disk(folder_id).await?;
    if row.is_default {
        if !row.is_enabled || row.read_only || row.health_status == "offline" {
            return Err(StorageError::Unavailable);
        }
        let stored_name = storage_service::unique_name(original).await?;
        let path = storage_service::store_upload(upload, &stored_name).await?;
        return Ok(Placed {
            disk_id: None,
            stored_name,
            path,
        });
    }
    let stored_name = unique_name_on(&row, original).await?;
    let path = storage_service::store_upload_on_disk(&row, upload, &stored_name).await?;
    Ok(Placed {
        disk_id: Some(row.id),
        stored_name,
        path,
    })
}

/// 503/507 thanh phan hoi `{success:false, message}`; loi khac di len tren.
pub fn reject(err: StorageError) -> respond::ApiResult {
    match err {
        StorageError::Other(inner) => Err(inner),
        other => Ok(respond::fail(other.status(), other.to_string())),
    }
}
