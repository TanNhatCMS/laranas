//! File_Version (Req 7): giu noi dung cu khi file bi ghi de, gioi han so
//! phien ban, khoi phuc, xoa cung file khi xoa vinh vien.
//!
//! - Noi dung phien ban nam o object rieng `versions/{file_id}/{version}`,
//!   tach khoi object song cua file (`files.path`).
//! - Quota: moi thay doi `used_bytes` goi `QuotaService::adjust` TRUOC khi
//!   sua `files` / `file_versions`, trong CUNG `db::transaction` (Req 8.4).
//!   Phien ban tinh vao quota cua chu file (`files.user_id`).
//! - Noi dung doc qua `storage::read_object` (gioi han 64 MiB).
//! - Object cua phien ban bi cat (retention) chi bi xoa sau khi transaction
//!   commit, de rollback khong mat du lieu.
use laravel::db::{self, col, values};
use laravel::storage::Bytes;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::File;
use crate::services::file_disk;
use crate::services::quota::{QuotaAccount, QuotaExceeded, QuotaService, parse_size};
use crate::services::storage::{self as storage_service, StorageError};

/// Gioi han phien ban moi file mac dinh (Req 7.3). Gia tri cau hinh nam o
/// `UploadConfig::max_file_versions` (env `FILE_VERSIONS_LIMIT`).
pub const DEFAULT_VERSION_LIMIT: usize = 20;

/// Mot hang `file_versions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersion {
    pub id: u64,
    pub file_id: u64,
    pub version_number: i64,
    pub size: String,
    pub content_hash: String,
    pub storage_path: String,
    pub created_by: u64,
    pub created_at: Timestamp,
}

#[derive(Debug)]
pub enum VersionError {
    /// File khong ton tai / da vao thung rac, hoac phien ban khong thuoc file.
    NotFound,
    /// File khong co noi dung luu tru (vd `link`, `path` rong).
    NoContent,
    /// Ghi se vuot quota cua chu file (handler tra 413).
    QuotaExceeded(QuotaExceeded),
    /// Noi dung phien ban khong con khop `content_hash`.
    HashMismatch,
    /// Disk cua file khong khai dung (503/507).
    Storage(StorageError),
    Db(laravel::Error),
}

impl From<StorageError> for VersionError {
    fn from(err: StorageError) -> Self {
        match err {
            StorageError::Other(inner) => Self::Db(inner),
            other => Self::Storage(other),
        }
    }
}

impl From<laravel::Error> for VersionError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

/// SHA-256 hex (64 ky tu) cua noi dung.
pub fn hash_content(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn version_storage_path(file_id: u64, version_number: i64) -> String {
    format!("versions/{file_id}/{version_number}")
}

/// So phien ban phai xoa de con toi da `limit` (Req 7.3). `limit` 0 duoc
/// coi la 1 de khong xoa sach lich su vua tao.
pub fn excess_versions(count: usize, limit: usize) -> usize {
    count.saturating_sub(limit.max(1))
}

fn row_to_version(row: &db::AnyRow) -> laravel::Result<FileVersion> {
    Ok(FileVersion {
        id: row.try_get("id")?,
        file_id: row.try_get("file_id")?,
        version_number: row.try_get("version_number")?,
        size: row.try_get("size")?,
        content_hash: row.try_get("content_hash")?,
        storage_path: row.try_get("storage_path")?,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
    })
}

pub struct FileVersionService;

impl FileVersionService {
    /// Cac phien ban cua file, version_number giam dan (Req 7.5).
    pub async fn list(file_id: u64) -> laravel::Result<Vec<FileVersion>> {
        let rows = db::query!(
            "SELECT id, file_id, version_number, size, content_hash, storage_path, created_by, created_at \
             FROM file_versions WHERE file_id = {file_id} ORDER BY version_number DESC"
        )
        .select()
        .await?;
        rows.iter().map(row_to_version).collect()
    }

    pub async fn find(file_id: u64, version_number: i64) -> laravel::Result<Option<FileVersion>> {
        let row = db::query!(
            "SELECT id, file_id, version_number, size, content_hash, storage_path, created_by, created_at \
             FROM file_versions WHERE file_id = {file_id} AND version_number = {version_number}"
        )
        .select_one()
        .await?;
        row.as_ref().map(row_to_version).transpose()
    }

    async fn next_number(file_id: u64) -> laravel::Result<i64> {
        let max = db::query!("SELECT COALESCE(MAX(version_number), 0) FROM file_versions WHERE file_id = {file_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        Ok(max + 1)
    }

    /// Ghi de noi dung file (Req 7.1, 7.2, 7.3): luu noi dung hien tai thanh
    /// phien ban moi, roi ghi `content` len object song, cap nhat
    /// `files.size`, cat bot phien ban cu qua `limit`. Tra file sau cap nhat.
    pub async fn replace(file: &File, content: Bytes, actor_id: u64, limit: usize) -> Result<File, VersionError> {
        let (current, path) = Self::load_current(file).await?;
        let new_size = content.len() as i64;
        // Noi dung cu chuyen sang phien ban (khong doi tong), noi dung moi cong them.
        Self::check_quota(file, new_size).await?;
        Self::write(file, &path, current, content, new_size, actor_id, limit).await
    }

    /// Khoi phuc phien ban (Req 7.4, 7.8): noi dung hien tai thanh phien ban
    /// moi, roi noi dung cua `version_number` tro thanh noi dung file.
    /// Phien ban duoc chon van con. Hash noi dung sau khoi phuc bang
    /// `content_hash` cua phien ban.
    pub async fn restore(file: &File, version_number: i64, actor_id: u64, limit: usize) -> Result<File, VersionError> {
        let version = Self::find(file.id, version_number)
            .await?
            .ok_or(VersionError::NotFound)?;
        let (current, path) = Self::load_current(file).await?;
        let target = file_disk::get(file.disk_id, &version.storage_path).await?;
        if hash_content(&target) != version.content_hash {
            return Err(VersionError::HashMismatch);
        }
        let target_size = target.len() as i64;
        Self::check_quota(file, target_size).await?;
        Self::write(file, &path, current, target, target_size, actor_id, limit).await
    }

    /// Doc noi dung song cua file; file phai con song va co `path`.
    async fn load_current(file: &File) -> Result<(Bytes, String), VersionError> {
        let fresh = File::find_alive(file.id).await?.ok_or(VersionError::NotFound)?;
        if fresh.file_type == "link" {
            return Err(VersionError::NoContent);
        }
        let path = fresh
            .path
            .clone()
            .filter(|p| !p.is_empty())
            .ok_or(VersionError::NoContent)?;
        let bytes = file_disk::get(fresh.disk_id, &path).await?;
        Ok((bytes, path))
    }

    async fn check_quota(file: &File, net_growth: i64) -> Result<(), VersionError> {
        match QuotaService::check_upload_in(file.user_id, file.folder_id, net_growth).await? {
            Some(exceeded) => Err(VersionError::QuotaExceeded(exceeded)),
            None => Ok(()),
        }
    }

    /// Phan chung cua `replace` va `restore`: luu `current` thanh phien ban
    /// moi, ghi `next` len object song. Tang quota = `next_size` (noi dung cu
    /// chi chuyen cho, phien ban moi cong dung bang do).
    async fn write(
        file: &File,
        live_path: &str,
        current: Bytes,
        next: Bytes,
        next_size: i64,
        actor_id: u64,
        limit: usize,
    ) -> Result<File, VersionError> {
        let file_id = file.id;
        let disk_id = file.disk_id;
        let account = QuotaService::account_for(file.user_id, file.folder_id).await?;
        let number = Self::next_number(file_id).await?;
        let version_path = version_storage_path(file_id, number);
        let hash = hash_content(&current);
        let current_size = current.len() as i64;
        let size_text = current_size.to_string();
        let new_size_text = next_size.to_string();

        file_disk::put(file.disk_id, &version_path, current).await?;

        let result = db::transaction(async |_tx| {
            QuotaService::adjust_account(account, next_size).await?;
            db::query!(
                "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
                 VALUES ({file_id}, {number}, {size_text}, {hash}, {version_path}, {actor_id})"
            )
            .insert()
            .await?;
            let now: Timestamp = laravel::now().into();
            db::table("files")
                .filter(col("id").eq(file_id))
                .update(values! { size: new_size_text.clone(), updated_at: now })
                .await?;
            let pruned = Self::prune_rows(file_id, account, limit).await?;
            file_disk::put(disk_id, live_path, next.clone())
                .await
                .map_err(StorageError::into_laravel)?;
            Ok(pruned)
        })
        .await;

        match result {
            Ok(pruned) => {
                Self::delete_objects_on(disk_id, &pruned).await;
                File::find_alive(file_id).await?.ok_or(VersionError::NotFound)
            }
            Err(err) => {
                Self::delete_objects_on(disk_id, std::slice::from_ref(&version_path)).await;
                Err(err.into())
            }
        }
    }

    /// Xoa hang phien ban cu nhat vuot `limit` va giai phong quota cua chung
    /// (goi trong transaction). Tra duong dan object can xoa sau commit.
    async fn prune_rows(file_id: u64, account: QuotaAccount, limit: usize) -> laravel::Result<Vec<String>> {
        let versions = Self::list(file_id).await?;
        let excess = excess_versions(versions.len(), limit);
        let mut paths = Vec::with_capacity(excess);
        // `list` giam dan: cac phien ban cu nhat nam o cuoi.
        for old in versions.iter().rev().take(excess) {
            let size = parse_size(file_id, &old.size);
            QuotaService::adjust_account(account, -size).await?;
            let id = old.id;
            db::query!("DELETE FROM file_versions WHERE id = {id}").update().await?;
            paths.push(old.storage_path.clone());
        }
        Ok(paths)
    }

    /// Go moi hang phien ban cua file, tra duong dan object (Req 7.7). Goi
    /// trong transaction xoa vinh vien, SAU `QuotaService::release_file` (da
    /// tinh ca phien ban, nen khong dieu chinh quota o day), roi goi
    /// `delete_objects` sau commit.
    pub async fn detach_all(file_id: u64) -> laravel::Result<Vec<String>> {
        let paths = Self::list(file_id).await?.into_iter().map(|v| v.storage_path).collect();
        db::query!("DELETE FROM file_versions WHERE file_id = {file_id}")
            .update()
            .await?;
        Ok(paths)
    }

    /// Nhu `detach_all`, kem `disk_id` cua file de xoa object tren dung disk.
    pub async fn detach_all_on(file: &File) -> laravel::Result<Vec<(Option<u64>, String)>> {
        let paths = Self::detach_all(file.id).await?;
        Ok(paths.into_iter().map(|path| (file.disk_id, path)).collect())
    }

    /// Nhu `delete_objects` nhung xoa tren disk cua file (phien ban nam cung
    /// disk voi file).
    pub async fn delete_objects_on(disk_id: Option<u64>, paths: &[String]) {
        for path in paths {
            if let Err(err) = file_disk::delete(disk_id, path).await {
                tracing::warn!(path = path.as_str(), error = %err, "could not delete stored file version content");
            }
        }
    }

    /// `delete_objects_on` cho danh sach `(disk_id, path)` cua `detach_all_on`.
    pub async fn delete_objects_of(objects: &[(Option<u64>, String)]) {
        for (disk_id, path) in objects {
            Self::delete_objects_on(*disk_id, std::slice::from_ref(path)).await;
        }
    }

    /// Xoa object luu tru; loi khong lam hong thao tac (chi ghi log) vi hang
    /// DB da dung, object mo coi co the don sau.
    pub async fn delete_objects(paths: &[String]) {
        for path in paths {
            if let Err(err) = storage_service::delete_object(path).await {
                tracing::warn!(path = path.as_str(), error = %err, "could not delete stored file version content");
            }
        }
    }
}
