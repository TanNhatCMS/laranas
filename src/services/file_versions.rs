//! File_Version (Req 7): giu noi dung cu khi file bi ghi de, gioi han so
//! phien ban, khoi phuc, xoa cung file khi xoa vinh vien.
//!
//! - Noi dung phien ban moi nam trong chunk store (`chunked = true`, manifest
//!   o `version_chunks`, cat co dinh `SERVER_CHUNK_BYTES`), nen hai phien ban
//!   gan giong nhau dung chung chunk. Phien ban cu (truoc P2) van la object
//!   rieng `versions/{file_id}/{version}` cho toi khi `backfill_chunks` chuyen.
//! - `ref_count` cua blob doi trong cung transaction tao/xoa hang phien ban.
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
use crate::services::chunk_store::{self, ChunkError, ChunkStore};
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
    /// Object rieng cua phien ban kieu cu; `None` khi `chunked`.
    pub storage_path: Option<String>,
    pub chunked: bool,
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

impl From<ChunkError> for VersionError {
    fn from(err: ChunkError) -> Self {
        match err {
            ChunkError::Storage(inner) => Self::Storage(inner),
            ChunkError::Db(inner) => Self::Db(inner),
            // Chunk mat hoac hong: noi dung phien ban khong con nguyen ven.
            ChunkError::NotFound(_) | ChunkError::HashMismatch(_) => Self::HashMismatch,
            other => Self::Db(laravel::Error::msg(other.to_string())),
        }
    }
}

/// Ket qua `FileVersionService::backfill_chunks`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BackfillReport {
    pub converted: usize,
    /// Object mat, hong hoac loi ghi: hang giu nguyen kieu cu.
    pub failed: usize,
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

fn row_to_version(row: &db::Row) -> laravel::Result<FileVersion> {
    Ok(FileVersion {
        id: row.try_get("id")?,
        file_id: row.try_get("file_id")?,
        version_number: row.try_get("version_number")?,
        size: row.try_get("size")?,
        content_hash: row.try_get("content_hash")?,
        storage_path: row.try_get("storage_path")?,
        chunked: row.try_get("chunked")?,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
    })
}

pub struct FileVersionService;

impl FileVersionService {
    /// Cac phien ban cua file, version_number giam dan (Req 7.5).
    pub async fn list(file_id: u64) -> laravel::Result<Vec<FileVersion>> {
        let rows = db::query!(
            "SELECT id, file_id, version_number, size, content_hash, storage_path, chunked, created_by, created_at \
             FROM file_versions WHERE file_id = {file_id} ORDER BY version_number DESC"
        )
        .select()
        .await?;
        rows.iter().map(row_to_version).collect()
    }

    pub async fn find(file_id: u64, version_number: i64) -> laravel::Result<Option<FileVersion>> {
        let row = db::query!(
            "SELECT id, file_id, version_number, size, content_hash, storage_path, chunked, created_by, created_at \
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
        let target = Self::content(file.disk_id, &version).await?;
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
        if file_disk::is_read_only(disk_id).await? {
            return Err(StorageError::Unavailable.into());
        }
        let account = QuotaService::account_for(file.user_id, file.folder_id).await?;
        let number = Self::next_number(file_id).await?;
        let hash = hash_content(&current);
        let size_text = current.len().to_string();
        let new_size_text = next_size.to_string();
        let next_hash = hash_content(&next);

        // Blob moi mo coi cho toi khi `retain`: neu transaction loi, GC don.
        let chunks = Self::store_chunks(disk_id, &current).await?;

        let result = db::transaction(async |_tx| {
            QuotaService::adjust_account(account, next_size).await?;
            let version_id = db::query!(
                "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, chunked, created_by) \
                 VALUES ({file_id}, {number}, {size_text}, {hash}, NULL, true, {actor_id}) RETURNING id"
            )
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::Error::msg("file_versions insert returned no id"))?;
            Self::attach_chunks(version_id, &chunks).await?;
            let now: Timestamp = laravel::now().into();
            db::table("files")
                .filter(col("id").eq(file_id))
                .update(values! { size: new_size_text.clone(), checksum_sha256: next_hash.clone(), updated_at: now })
                .await?;
            // Noi dung song doi: manifest cu (neu co) khong con dung.
            Self::release_current_manifest(file_id).await?;
            let pruned = Self::prune_rows(file_id, account, limit).await?;
            file_disk::put(disk_id, live_path, next.clone())
                .await
                .map_err(StorageError::into_laravel)?;
            Ok(pruned)
        })
        .await;

        let pruned = result?;
        Self::delete_objects_on(disk_id, &pruned).await;
        File::find_alive(file_id).await?.ok_or(VersionError::NotFound)
    }

    /// Ghi `bytes` vao chunk store (cat co dinh), tra `(hash, size)` theo thu tu.
    async fn store_chunks(disk_id: Option<u64>, bytes: &Bytes) -> Result<Vec<(String, i64)>, ChunkError> {
        let mut chunks = Vec::new();
        for piece in chunk_store::split(bytes) {
            let blob = ChunkStore::put(disk_id, piece).await?;
            chunks.push((blob.hash, blob.size));
        }
        Ok(chunks)
    }

    /// Ghi manifest cua phien ban va giu tham chieu toi cac blob (trong
    /// transaction cua thao tac tao phien ban).
    async fn attach_chunks(version_id: i64, chunks: &[(String, i64)]) -> laravel::Result<()> {
        for (index, (hash, size)) in chunks.iter().enumerate() {
            let index = index as i64;
            db::query!(
                "INSERT INTO version_chunks (file_version_id, chunk_index, chunk_hash, chunk_size) \
                 VALUES ({version_id}, {index}, {hash}, {size})"
            )
            .insert()
            .await?;
        }
        let hashes: Vec<String> = chunks.iter().map(|(hash, _)| hash.clone()).collect();
        ChunkStore::retain(&hashes)
            .await
            .map_err(|err| laravel::Error::msg(err.to_string()))
    }

    /// Bo manifest cua noi dung hien tai (`file_chunks`) va tra tham chieu
    /// blob cua no. Goi trong transaction cua thao tac doi noi dung / xoa file.
    pub async fn release_current_manifest(file_id: u64) -> laravel::Result<()> {
        let rows = db::query!("SELECT chunk_hash FROM file_chunks WHERE file_id = {file_id}")
            .select()
            .await?;
        if rows.is_empty() {
            return Ok(());
        }
        let hashes = rows
            .iter()
            .map(|row| row.try_get::<String>("chunk_hash"))
            .collect::<laravel::Result<Vec<_>>>()?;
        ChunkStore::release(&hashes).await?;
        db::query!("DELETE FROM file_chunks WHERE file_id = {file_id}")
            .update()
            .await?;
        Ok(())
    }

    async fn chunk_hashes(version_id: u64) -> laravel::Result<Vec<String>> {
        let rows = db::query!(
            "SELECT chunk_hash FROM version_chunks WHERE file_version_id = {version_id} ORDER BY chunk_index"
        )
        .select()
        .await?;
        rows.iter().map(|row| row.try_get::<String>("chunk_hash")).collect()
    }

    /// Bo tham chieu cua phien ban toi blob (truoc khi xoa hang; `version_chunks`
    /// di theo ON DELETE CASCADE). Tra object rieng can xoa sau commit (ban cu).
    async fn release(version: &FileVersion) -> laravel::Result<Option<String>> {
        if version.chunked {
            ChunkStore::release(&Self::chunk_hashes(version.id).await?).await?;
        }
        Ok(version.storage_path.clone())
    }

    /// Noi dung cua phien ban: ghep tu chunk (moi chunk da kiem hash) hoac doc
    /// object rieng kieu cu tren disk cua file.
    pub async fn content(disk_id: Option<u64>, version: &FileVersion) -> Result<Bytes, VersionError> {
        if let (false, Some(path)) = (version.chunked, &version.storage_path) {
            return Ok(file_disk::get(disk_id, path).await?);
        }
        let mut buffer = Vec::new();
        for hash in Self::chunk_hashes(version.id).await? {
            buffer.extend_from_slice(&ChunkStore::get(&hash).await?);
        }
        Ok(Bytes::from(buffer))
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
            let object = Self::release(old).await?;
            let id = old.id;
            db::query!("DELETE FROM file_versions WHERE id = {id}").update().await?;
            paths.extend(object);
        }
        Ok(paths)
    }

    /// Chuyen phien ban kieu cu (object rieng) sang chunk store, `batch` hang
    /// moi luot doc, moi hang mot transaction. Idempotent: hang da `chunked`
    /// bi bo qua; hang loi (object mat, sai hash) giu nguyen kieu cu va duoc
    /// thu lai o lan chay sau.
    pub async fn backfill_chunks(batch: i64) -> laravel::Result<BackfillReport> {
        let mut report = BackfillReport::default();
        let mut after = 0_u64;
        loop {
            let rows = db::query!(
                "SELECT v.id, v.file_id, v.version_number, v.size, v.content_hash, v.storage_path, v.chunked, \
                 v.created_by, v.created_at, f.disk_id \
                 FROM file_versions v JOIN files f ON f.id = v.file_id \
                 WHERE v.chunked = false AND v.storage_path IS NOT NULL AND v.id > {after} \
                 ORDER BY v.id LIMIT {batch}"
            )
            .select()
            .await?;
            if rows.is_empty() {
                break;
            }
            for row in &rows {
                let version = row_to_version(row)?;
                let disk_id: Option<u64> = row.try_get("disk_id")?;
                after = version.id;
                match Self::convert_to_chunks(disk_id, &version).await {
                    Ok(()) => report.converted += 1,
                    Err(err) => {
                        report.failed += 1;
                        tracing::warn!(version_id = version.id, error = ?err, "could not move file version into the chunk store");
                    }
                }
            }
        }
        Ok(report)
    }

    /// Chuyen mot phien ban kieu cu sang chunk (dung cho backfill va khi client
    /// hoi manifest cua phien ban chua chuyen).
    pub async fn convert_to_chunks(disk_id: Option<u64>, version: &FileVersion) -> Result<(), VersionError> {
        let bytes = Self::content(disk_id, version).await?;
        if hash_content(&bytes) != version.content_hash {
            return Err(VersionError::HashMismatch);
        }
        let chunks = Self::store_chunks(disk_id, &bytes).await?;
        let id = version.id;
        let version_id = id as i64;
        db::transaction(async |_tx| {
            let updated = db::query!(
                "UPDATE file_versions SET chunked = true, storage_path = NULL WHERE id = {id} AND chunked = false"
            )
            .update()
            .await?;
            if updated == 0 {
                return Err(laravel::Error::msg("file version was already converted"));
            }
            Self::attach_chunks(version_id, &chunks).await
        })
        .await?;
        if let Some(path) = &version.storage_path {
            Self::delete_objects_on(disk_id, std::slice::from_ref(path)).await;
        }
        Ok(())
    }

    /// Go moi hang phien ban cua file, tra duong dan object (Req 7.7). Goi
    /// trong transaction xoa vinh vien, SAU `QuotaService::release_file` (da
    /// tinh ca phien ban, nen khong dieu chinh quota o day), roi goi
    /// `delete_objects` sau commit.
    pub async fn detach_all(file_id: u64) -> laravel::Result<Vec<String>> {
        let mut paths = Vec::new();
        for version in Self::list(file_id).await? {
            paths.extend(Self::release(&version).await?);
        }
        Self::release_current_manifest(file_id).await?;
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
