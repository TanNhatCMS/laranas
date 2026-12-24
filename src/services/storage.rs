use crate::models::{File, StorageDisk};
use crate::services::disk_registry::DiskHandle;
use crate::services::{disk_registry, disk_usage, file_disk, messages};
use laravel::http::UploadedFile;
use laravel::storage::{self, Bytes};
use laravel::time::ToSpan;

/// Dat ten chong trung trong thu muc `files/` (giong goc: `basename(n).ext`).
pub async fn unique_name(original: &str) -> laravel::Result<String> {
    let (base, ext) = split_name(original);
    let mut name = original.to_string();
    let mut counter = 1;
    while storage::exists(&format!("files/{name}")).await? {
        name = match &ext {
            Some(ext) => format!("{base}({counter}).{ext}"),
            None => format!("{base}({counter})"),
        };
        counter += 1;
    }
    Ok(name)
}

fn split_name(name: &str) -> (String, Option<String>) {
    match name.rfind('.') {
        Some(idx) if idx > 0 => (name[..idx].to_string(), Some(name[idx + 1..].to_string())),
        _ => (name.to_string(), None),
    }
}

/// Ghi mot file upload len disk mac dinh (`FILESYSTEM_DISK`), tra duong dan
/// luu trong DB (vd `files/anh(1).png`).
pub async fn store_upload(file: &UploadedFile, name: &str) -> laravel::Result<String> {
    let path = format!("files/{name}");
    let bytes = file.bytes().await?;
    storage::put(&path, bytes).await?;
    Ok(path)
}

/// Xoa object khoi disk mac dinh (chi goi khi file khong phai `link` va co
/// `path`). Loi "khong co file" duoc bo qua — file co the da mat truoc do.
pub async fn delete_object(path: &str) -> laravel::Result<()> {
    match storage::delete(path).await {
        Ok(()) => Ok(()),
        Err(err) if is_not_found(&err) => Ok(()),
        Err(err) => Err(err),
    }
}

fn is_not_found(err: &laravel::Error) -> bool {
    // `storage::delete` tren file khong ton tai tra `storage::NotFound`;
    // nhan dien qua ten type de khong phu thuoc vao API render loi.
    err.type_name().ends_with("NotFound")
}

/// Doc toan bo object (gioi han 64 MiB — file lon hon doc qua `read_stream`
/// o handler `viewFile`).
pub async fn read_object(path: &str) -> laravel::Result<Bytes> {
    storage::get_with_limit(path, 64 * 1024 * 1024).await
}

/// URL ky tam thoi toi route `file.view` (mac dinh 3 phut, nhu goc).
pub fn temporary_file_url(encoded_path: &str, minutes: i64) -> laravel::Result<String> {
    laravel::url::temporary_signed_route(
        crate::http::handlers::files::view_file,
        minutes.minutes(),
        encoded_path.to_string(),
    )
}

/// Nhu `temporary_file_url` nhung theo id file (route `/view/file/{id}`).
pub fn temporary_file_url_by_id(file_id: u64, minutes: i64) -> laravel::Result<String> {
    laravel::url::temporary_signed_route(
        crate::http::handlers::files::view_file_by_id,
        minutes.minutes(),
        file_id,
    )
}

/// Loi ghi/doc theo disk; handler anh xa sang ma HTTP qua `status()`.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// Disk bi tat, chi doc hoac ngoai tuyen (503).
    #[error("{}", messages::disk_unavailable())]
    Unavailable,
    /// Disk cua file dang ngoai tuyen khi doc/xoa (503).
    #[error("{}", messages::disk_offline())]
    Offline,
    /// Disk `local` khong du cho trong (507); `free` la so byte con trong.
    #[error("{}", messages::disk_insufficient_space(*free))]
    InsufficientSpace { free: u64 },
    /// O cache cua cac o tu xa dang ngoai tuyen (503).
    #[error("{}", messages::remote_cache_offline())]
    CacheOffline,
    #[error("{0}")]
    Other(laravel::Error),
}
impl StorageError {
    /// Chuyen sang `laravel::Error` mang dung ma HTTP (503/507).
    pub fn into_laravel(self) -> laravel::Error {
        match self {
            Self::Other(inner) => inner,
            other => laravel::Error::new(other.status(), other),
        }
    }
    pub fn status(&self) -> u16 {
        match self {
            Self::Unavailable | Self::Offline | Self::CacheOffline => 503,
            Self::InsufficientSpace { .. } => 507,
            Self::Other(err) => err.status().as_u16(),
        }
    }
}
impl From<laravel::Error> for StorageError {
    fn from(err: laravel::Error) -> Self {
        Self::Other(err)
    }
}

/// Nhu `store_upload` nhung ghi vao `disk` cu the (Req 4.6, 4.7).
pub async fn store_upload_on_disk(disk: &StorageDisk, file: &UploadedFile, name: &str) -> Result<String, StorageError> {
    let bytes = file.bytes().await.map_err(|e| StorageError::Other(e.into()))?;
    store_bytes_on_disk(disk, bytes, name).await
}
/// 503 khi disk bi tat, chi doc hoac ngoai tuyen (Req 4.6).
pub fn check_available(disk: &StorageDisk) -> Result<(), StorageError> {
    if !disk.is_enabled || disk.read_only || disk.health_status == "offline" {
        return Err(StorageError::Unavailable);
    }
    Ok(())
}
/// 507 kem `free` khi disk `local` co `free < size` (Req 4.7); s3 khong bao gio bi tu choi.
pub fn check_space(disk: &StorageDisk, free: Option<u64>, size: u64) -> Result<(), StorageError> {
    match free {
        Some(free) if disk.driver == "local" && size > free => Err(StorageError::InsufficientSpace { free }),
        _ => Ok(()),
    }
}
/// 507 kem phan con lai khi ghi `size` byte lam vuot `quota_bytes` cua disk
/// (`stored` la dung luong LaraNAS da luu tren disk).
pub fn check_quota(disk: &StorageDisk, stored: u64, size: u64) -> Result<(), StorageError> {
    let Some(quota) = disk.quota_bytes else { return Ok(()) };
    let quota = u64::try_from(quota).unwrap_or(0);
    if stored.saturating_add(size) > quota {
        return Err(StorageError::InsufficientSpace {
            free: quota.saturating_sub(stored),
        });
    }
    Ok(())
}
/// Gioi han upload (`quota_bytes`) va cho trong that cua nha cung cap (MinIO,
/// RustFS) cho disk khong phai `local`; disk local do bang phan vung (`check_space`).
pub async fn check_limits(disk: &StorageDisk, size: u64) -> Result<(), StorageError> {
    if disk.quota_bytes.is_some() {
        check_quota(disk, disk_usage::stored_bytes(disk).await?, size)?;
    }
    if disk.driver != "local"
        && let Some(free) = disk_usage::usage(disk).await?.free
        && size > free
    {
        return Err(StorageError::InsufficientSpace { free });
    }
    Ok(())
}
/// Quyet dinh thuan tuy cua mot lan ghi: san sang va du cho.
pub fn check_writable(disk: &StorageDisk, free: Option<u64>, size: u64) -> Result<(), StorageError> {
    check_available(disk)?;
    check_space(disk, free, size)
}
/// Phan loi cua `store_upload_on_disk` tren du lieu da doc.
pub async fn store_bytes_on_disk(disk: &StorageDisk, bytes: Vec<u8>, name: &str) -> Result<String, StorageError> {
    check_available(disk)?;
    if disk.driver == "local" {
        let usage = disk_usage::usage(disk).await?;
        check_space(disk, usage.free, bytes.len() as u64)?;
    }
    check_limits(disk, bytes.len() as u64).await?;
    if disk_registry::is_remote_driver(&disk.driver) {
        crate::services::remote_disk::ensure_upload_room(bytes.len() as u64).await?;
    }
    let path = format!("files/{name}");
    disk_registry::open_disk(disk)
        .await?
        .put(&path, Bytes::from(bytes))
        .await?;
    disk_usage::invalidate(disk.id);
    Ok(path)
}
/// Disk rieng cua file; `None` nghia la Default_Disk (duong cu).
async fn disk_of(file: &File) -> Result<Option<DiskHandle>, StorageError> {
    let Some(id) = file.disk_id else { return Ok(None) };
    let disk = disk_registry::DiskRegistry::find(id)
        .await
        .map_err(|e| StorageError::Other(laravel::Error::msg(e.to_string())))?;
    if disk.health_status == "offline" {
        return Err(StorageError::Offline);
    }
    Ok(Some(disk_registry::open_disk(&disk).await?))
}
fn file_path(file: &File) -> laravel::Result<&str> {
    file.path
        .as_deref()
        .ok_or_else(|| laravel::Error::msg("file has no stored path"))
}
/// Doc object cua file tren dung disk (Req 4.8); `disk_id = NULL` -> Default_Disk.
pub async fn read_object_for_file(file: &File) -> laravel::Result<Bytes> {
    let path = file_path(file)?;
    match disk_of(file).await.map_err(StorageError::into_laravel)? {
        None => read_object(path).await,
        Some(disk) => disk.get_with_limit(path, 64 * 1024 * 1024).await,
    }
}
/// Xoa object cua file tren dung disk (Req 4.9); bo qua loi "khong co file".
/// Disk chi doc: giu nguyen object, chi hang DB bi xoa.
pub async fn delete_object_for_file(file: &File) -> laravel::Result<()> {
    let path = file_path(file)?;
    if file_disk::is_read_only(file.disk_id).await? {
        return Ok(());
    }
    match disk_of(file).await.map_err(StorageError::into_laravel)? {
        None => delete_object(path).await,
        Some(disk) => match disk.delete(path).await {
            Ok(()) => Ok(()),
            Err(err) if is_not_found(&err) => Ok(()),
            Err(err) => Err(err),
        },
    }
}
