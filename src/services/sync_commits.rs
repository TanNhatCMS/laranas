//! Delta upload (docs/ke-hoach-delta-sync.md, P4): negotiation -> chunks ->
//! commit, va manifest cho client tai delta.
//!
//! - Client chia noi dung thanh chunk (thuat toan tuy y, moi chunk
//!   1..=`MAX_CHUNK_BYTES`) va gui danh sach hash. Server tra cac hash con
//!   thieu; client gui bytes cua chung roi commit.
//! - Chong do hash: chi bo qua chunk ma CHINH user do doc duoc (thuoc mot
//!   file / phien ban trong folder ho co quyen `read`). Chunk chi nguoi khac co
//!   van bi bao thieu: client phai gui bytes (chung minh so huu); blob da co thi
//!   bytes bi bo, khong luu them. Tai chunk ve cung theo luat do.
//! - Ten da co trong folder ma client khong gui `file_id`: ghi de file do (nhu
//!   upload thuong); can quyen `update`, handler kiem qua `existing_named`.
//! - Commit ghep chunk thanh noi dung, kiem `checksum_sha256` (neu client gui), roi di qua
//!   `FileVersionService::replace` (ban cu thanh phien ban, ghep trong bo nho nen toi da
//!   `REPLACE_MAX_BYTES`) hoac tao file moi (ghi theo luong, khong gioi han ngoai quota);
//!   sau do ghi manifest hien tai (`file_chunks`).
//! - Object day du cua noi dung hien tai van duoc giu (`files.path`): thumbnail, preview,
//!   tai xuong va presigned S3 doc no; chunk store giu lich su va nguon delta.
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use laravel::db;
use laravel::model::create;
use laravel::storage::Bytes;
use laravel::stream::try_stream;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::models::{File, User};
use crate::services::changes::{ChangeAction, Changes};
use crate::services::chunk_store::{self, ChunkError, ChunkStore, MAX_CHUNK_BYTES, is_valid_hash};
use crate::services::file_disk;
use crate::services::file_versions::{FileVersionService, VersionError, hash_content};
use crate::services::placement;
use crate::services::quota::{QuotaExceeded, QuotaService};
use crate::services::storage::StorageError;
use crate::services::upload_sessions::file_type_for_name;

/// Negotiation het han sau 24 gio.
pub const NEGOTIATION_TTL_HOURS: i64 = 24;

/// Ghi de file co san ghep noi dung trong bo nho (nhu upload session).
pub const REPLACE_MAX_BYTES: i64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChunkRef {
    pub hash: String,
    pub size: i64,
}

#[derive(Debug, Clone)]
pub struct NegotiationInput {
    pub folder_id: u64,
    pub file_id: Option<u64>,
    pub name: String,
    pub size: i64,
    pub checksum_sha256: Option<String>,
    pub base_version: Option<i64>,
    pub chunks: Vec<ChunkRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Negotiation {
    pub id: u64,
    pub user_id: u64,
    pub folder_id: u64,
    pub file_id: Option<u64>,
    pub name: String,
    pub size: i64,
    pub checksum_sha256: Option<String>,
    pub base_version: Option<i64>,
    pub expires_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Manifest {
    pub file_id: u64,
    /// `files.version` khi la noi dung hien tai; `version_number` khi la phien ban cu.
    pub version: i64,
    pub checksum_sha256: String,
    pub size: i64,
    pub chunks: Vec<ChunkRef>,
}

#[derive(Debug)]
pub enum Committed {
    Created(File),
    Updated(File),
    /// `base_version` lech va client chon `on_conflict = copy`.
    ConflictCopy(File),
}

impl Committed {
    pub fn file(&self) -> &File {
        match self {
            Self::Created(file) | Self::Updated(file) | Self::ConflictCopy(file) => file,
        }
    }
}

#[derive(Debug)]
pub enum SyncError {
    /// Du lieu client khong hop le (400).
    Invalid(String),
    NotFound,
    /// Ten da co trong folder (400, nhu upload thuong).
    NameTaken,
    /// Ghi de file co san voi noi dung lon hon `REPLACE_MAX_BYTES` (413).
    TooLarge,
    QuotaExceeded(QuotaExceeded),
    /// Con chunk chua gui (400, kem danh sach).
    MissingChunks(Vec<String>),
    /// `base_version` lech (409).
    Conflict(i64),
    Version(VersionError),
    Chunk(ChunkError),
    Storage(StorageError),
    Db(laravel::Error),
}

impl From<laravel::Error> for SyncError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

impl From<ChunkError> for SyncError {
    fn from(err: ChunkError) -> Self {
        Self::Chunk(err)
    }
}

impl From<VersionError> for SyncError {
    fn from(err: VersionError) -> Self {
        Self::Version(err)
    }
}

impl From<StorageError> for SyncError {
    fn from(err: StorageError) -> Self {
        match err {
            StorageError::Other(inner) => Self::Db(inner),
            other => Self::Storage(other),
        }
    }
}

fn checksum_mismatch() -> SyncError {
    SyncError::Invalid("checksum_sha256 không khớp nội dung đã ghép.".to_string())
}

fn update_hasher(hasher: &Mutex<Sha256>, bytes: &[u8]) -> laravel::Result<()> {
    hasher
        .lock()
        .map_err(|_| laravel::Error::msg("checksum hasher poisoned"))?
        .update(bytes);
    Ok(())
}

/// Noi dung cac chunk theo thu tu, doc tung chunk khi duoc keo; cap nhat
/// `hasher` tren bytes goc.
fn chunks_stream(
    hashes: Vec<String>,
    hasher: Arc<Mutex<Sha256>>,
) -> impl laravel::stream::Stream<Item = Result<Bytes, laravel::Error>> + Send + 'static {
    try_stream! {
        for hash in hashes {
            let bytes = ChunkStore::get(&hash)
                .await
                .map_err(|err| laravel::Error::msg(format!("chunk {hash}: {err}")))?;
            update_hasher(&hasher, &bytes)?;
            yield bytes;
        }
    }
}

/// Kiem manifest client gui: hash hop le, moi chunk 1..=`MAX_CHUNK_BYTES`,
/// tong bang `size`, `checksum_sha256` (neu co) la hash hop le.
pub fn validate_manifest(size: i64, checksum: Option<&str>, chunks: &[ChunkRef]) -> Result<(), String> {
    if checksum.is_some_and(|checksum| !is_valid_hash(checksum)) {
        return Err("checksum_sha256 phải là SHA-256 dạng hex thường.".to_string());
    }
    let mut total: i64 = 0;
    for (index, chunk) in chunks.iter().enumerate() {
        if !is_valid_hash(&chunk.hash) {
            return Err(format!("Chunk {index}: hash không hợp lệ."));
        }
        if chunk.size < 1 || chunk.size > MAX_CHUNK_BYTES as i64 {
            return Err(format!(
                "Chunk {index}: kích thước phải từ 1 đến {MAX_CHUNK_BYTES} byte."
            ));
        }
        total = total.saturating_add(chunk.size);
    }
    if total != size {
        return Err(format!("Tổng kích thước các chunk ({total}) khác size ({size})."));
    }
    Ok(())
}

/// Ten ban xung dot: `bao-cao (bản xung đột 2026-12-12 10-30-00).docx`.
pub fn conflict_name(name: &str, at: Timestamp) -> String {
    let stamp = at.strftime("%Y-%m-%d %H-%M-%S").to_string();
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} (bản xung đột {stamp}).{ext}"),
        _ => format!("{name} (bản xung đột {stamp})"),
    }
}

fn row_to_negotiation(row: &db::Row) -> laravel::Result<Negotiation> {
    Ok(Negotiation {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        folder_id: row.try_get("folder_id")?,
        file_id: row.try_get("file_id")?,
        name: row.try_get("name")?,
        size: row.try_get("size")?,
        checksum_sha256: row.try_get("checksum_sha256")?,
        base_version: row.try_get("base_version")?,
        expires_at: row.try_get("expires_at")?,
    })
}

fn rows_to_chunks(rows: &[db::Row]) -> laravel::Result<Vec<ChunkRef>> {
    rows.iter()
        .map(|row| {
            Ok(ChunkRef {
                hash: row.try_get("chunk_hash")?,
                size: row.try_get::<i64>("chunk_size")?,
            })
        })
        .collect()
}

pub struct SyncCommits;

impl SyncCommits {
    /// Cac hash trong `hashes` ma `user` doc duoc qua mot file / phien ban
    /// trong folder co quyen `read` (admin toan cuc: moi blob da luu).
    pub async fn owned_hashes(user: &User, hashes: &[String]) -> laravel::Result<HashSet<String>> {
        if hashes.is_empty() {
            return Ok(HashSet::new());
        }
        let Some(folders) = Changes::readable_folders(user).await? else {
            return ChunkStore::existing(hashes).await;
        };
        if folders.is_empty() {
            return Ok(HashSet::new());
        }
        let folders: Vec<u64> = folders.into_iter().collect();
        let rows = db::query!(
            "SELECT c.chunk_hash AS hash FROM version_chunks c \
             JOIN file_versions v ON v.id = c.file_version_id JOIN files f ON f.id = v.file_id \
             WHERE f.folder_id IN ({...folders}) AND c.chunk_hash IN ({...hashes}) \
             UNION \
             SELECT c.chunk_hash AS hash FROM file_chunks c JOIN files f ON f.id = c.file_id \
             WHERE f.folder_id IN ({...folders}) AND c.chunk_hash IN ({...hashes})"
        )
        .select()
        .await?;
        rows.iter().map(|row| row.try_get::<String>("hash")).collect()
    }

    /// Tao negotiation; tra no kem cac hash phai gui (khong lap, theo thu tu).
    /// Quyen tren folder / file do handler kiem truoc.
    pub async fn negotiate(user: &User, input: NegotiationInput) -> Result<(Negotiation, Vec<String>), SyncError> {
        validate_manifest(input.size, input.checksum_sha256.as_deref(), &input.chunks).map_err(SyncError::Invalid)?;
        let mut input = input;
        if input.file_id.is_none() {
            input.file_id = Self::existing_named(input.folder_id, &input.name)
                .await?
                .map(|file| file.id);
        }
        if input.file_id.is_some() && input.size > REPLACE_MAX_BYTES {
            return Err(SyncError::TooLarge);
        }
        let growth = match input.file_id {
            Some(file_id) => {
                let file = File::find_alive(file_id).await?.ok_or(SyncError::NotFound)?;
                if file.folder_id != input.folder_id {
                    return Err(SyncError::Invalid("file_id không thuộc folder_id.".to_string()));
                }
                // Noi dung cu thanh phien ban: van tinh quota, nhu `replace`.
                input.size
            }
            None => input.size,
        };
        if let Some(exceeded) = QuotaService::check_upload_in(user.id, input.folder_id, growth).await? {
            return Err(SyncError::QuotaExceeded(exceeded));
        }

        let hashes: Vec<String> = input.chunks.iter().map(|chunk| chunk.hash.clone()).collect();
        let owned = Self::owned_hashes(user, &hashes).await?;
        let mut missing = Vec::new();
        let mut seen = HashSet::new();
        for hash in &hashes {
            if !owned.contains(hash) && seen.insert(hash.clone()) {
                missing.push(hash.clone());
            }
        }

        let now: Timestamp = laravel::now().into();
        let expires_at = now
            .checked_add(NEGOTIATION_TTL_HOURS.hours())
            .map_err(|err| laravel::Error::msg(format!("cannot compute negotiation expiry: {err}")))?;
        let (user_id, folder_id, file_id) = (user.id, input.folder_id, input.file_id);
        let (name, size, checksum, base) = (
            input.name.clone(),
            input.size,
            input.checksum_sha256.clone(),
            input.base_version,
        );
        let chunks = input.chunks.clone();
        let id = db::transaction(async |_tx| {
            let id = db::query!(
                "INSERT INTO chunk_negotiations \
                 (user_id, folder_id, file_id, name, size, checksum_sha256, base_version, expires_at, created_at, updated_at) \
                 VALUES ({user_id}, {folder_id}, {file_id}, {name}, {size}, {checksum}, {base}, {expires_at}, {now}, {now}) \
                 RETURNING id"
            )
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::Error::msg("chunk_negotiations insert returned no id"))?;
            for (index, chunk) in chunks.iter().enumerate() {
                let index = index as i64;
                let (hash, chunk_size) = (&chunk.hash, chunk.size);
                let needed = !owned.contains(hash);
                db::query!(
                    "INSERT INTO negotiation_chunks (chunk_negotiation_id, chunk_index, chunk_hash, chunk_size, needed) \
                     VALUES ({id}, {index}, {hash}, {chunk_size}, {needed})"
                )
                .insert()
                .await?;
            }
            Ok(id as u64)
        })
        .await?;
        let negotiation = Self::find(id, user.id).await?.ok_or(SyncError::NotFound)?;
        Ok((negotiation, missing))
    }

    /// File con song ten `name` trong folder: upload trung ten ghi de no.
    pub async fn existing_named(folder_id: u64, name: &str) -> laravel::Result<Option<File>> {
        File::query()
            .filter(File::deleted_at.is_null() & File::name.eq(name.to_string()) & File::folder_id.eq(folder_id))
            .first()
            .await
    }

    /// Negotiation con han cua user.
    pub async fn find(id: u64, user_id: u64) -> laravel::Result<Option<Negotiation>> {
        let now: Timestamp = laravel::now().into();
        let row = db::query!(
            "SELECT id, user_id, folder_id, file_id, name, size, checksum_sha256, base_version, expires_at \
             FROM chunk_negotiations WHERE id = {id} AND user_id = {user_id} AND expires_at > {now}"
        )
        .select_one()
        .await?;
        row.as_ref().map(row_to_negotiation).transpose()
    }

    /// Nhan bytes cua mot chunk ma mot negotiation con han cua user dang can.
    /// Server tu tinh hash; blob da co thi khong ghi lai.
    pub async fn receive(user_id: u64, hash: &str, bytes: Bytes) -> Result<(), SyncError> {
        if !is_valid_hash(hash) {
            return Err(SyncError::Invalid("Hash không hợp lệ.".to_string()));
        }
        let now: Timestamp = laravel::now().into();
        let folder_id = db::query!(
            "SELECT n.folder_id FROM negotiation_chunks c JOIN chunk_negotiations n ON n.id = c.chunk_negotiation_id \
             WHERE c.chunk_hash = {hash} AND c.needed = true AND n.user_id = {user_id} AND n.expires_at > {now} \
             ORDER BY n.id DESC LIMIT 1"
        )
        .scalar::<u64>()
        .await?
        .ok_or(SyncError::NotFound)?;
        chunk_store::check_size(bytes.len())?;
        if hash_content(&bytes) != hash {
            return Err(SyncError::Invalid("Nội dung chunk không khớp hash.".to_string()));
        }
        let disk = placement::choose_disk(folder_id).await?;
        let disk_id = (!disk.is_default).then_some(disk.id);
        ChunkStore::put(disk_id, bytes).await?;
        db::query!(
            "UPDATE negotiation_chunks SET received = true WHERE chunk_hash = {hash} AND chunk_negotiation_id IN \
             (SELECT id FROM chunk_negotiations WHERE user_id = {user_id} AND expires_at > {now})"
        )
        .update()
        .await?;
        Ok(())
    }

    /// Ghep chunk thanh noi dung va ghi vao file (moi hoac co san).
    /// `on_conflict_copy`: `base_version` lech thi tao ban xung dot thay vi 409.
    pub async fn commit(
        user: &User,
        negotiation: &Negotiation,
        on_conflict_copy: bool,
        versions_limit: usize,
    ) -> Result<Committed, SyncError> {
        let id = negotiation.id;
        let rows = db::query!(
            "SELECT chunk_hash, chunk_size, needed, received FROM negotiation_chunks \
             WHERE chunk_negotiation_id = {id} ORDER BY chunk_index"
        )
        .select()
        .await?;
        let chunks = rows_to_chunks(&rows)?;
        let hashes: Vec<String> = chunks.iter().map(|chunk| chunk.hash.clone()).collect();
        let stored = ChunkStore::existing(&hashes).await?;
        let mut missing = Vec::new();
        for row in &rows {
            let hash: String = row.try_get("chunk_hash")?;
            let waiting = row.try_get::<bool>("needed")? && !row.try_get::<bool>("received")?;
            if (waiting || !stored.contains(&hash)) && !missing.contains(&hash) {
                missing.push(hash);
            }
        }
        if !missing.is_empty() {
            return Err(SyncError::MissingChunks(missing));
        }

        let committed = match negotiation.file_id {
            Some(file_id) => {
                let file = File::find_alive(file_id).await?.ok_or(SyncError::NotFound)?;
                match Changes::claim_file(file.id, negotiation.base_version).await? {
                    Ok(_) => {
                        let mut content = Vec::with_capacity(usize::try_from(negotiation.size).unwrap_or(0));
                        for hash in &hashes {
                            content.extend_from_slice(&ChunkStore::get(hash).await?);
                        }
                        if negotiation
                            .checksum_sha256
                            .as_ref()
                            .is_some_and(|checksum| *checksum != hash_content(&content))
                        {
                            return Err(checksum_mismatch());
                        }
                        let file =
                            FileVersionService::replace(&file, Bytes::from(content), user.id, versions_limit).await?;
                        Committed::Updated(file)
                    }
                    Err(conflict) if !on_conflict_copy => return Err(SyncError::Conflict(conflict.current_version)),
                    Err(_) => {
                        let name = conflict_name(&negotiation.name, laravel::now().into());
                        Committed::ConflictCopy(Self::create_file(user.id, negotiation, &name, &hashes).await?)
                    }
                }
            }
            None => {
                let taken = File::query()
                    .filter(
                        File::deleted_at.is_null()
                            & File::name.eq(negotiation.name.clone())
                            & File::folder_id.eq(negotiation.folder_id),
                    )
                    .count()
                    .await?
                    > 0;
                if taken && !on_conflict_copy {
                    return Err(SyncError::NameTaken);
                }
                let name = if taken {
                    conflict_name(&negotiation.name, laravel::now().into())
                } else {
                    negotiation.name.clone()
                };
                Committed::Created(Self::create_file(user.id, negotiation, &name, &hashes).await?)
            }
        };

        let file_id = committed.file().id;
        db::transaction(async |_tx| {
            Self::set_current_manifest(file_id, &chunks).await?;
            db::query!("DELETE FROM chunk_negotiations WHERE id = {id}")
                .update()
                .await?;
            Ok(())
        })
        .await?;
        let action = match committed {
            Committed::Updated(_) => ChangeAction::Updated,
            _ => ChangeAction::Created,
        };
        let file = File::find_alive(file_id).await?.ok_or(SyncError::NotFound)?;
        Changes::record_file(Some(user.id), action, file.id, file.folder_id, None).await?;
        Ok(match committed {
            Committed::Created(_) => Committed::Created(file),
            Committed::Updated(_) => Committed::Updated(file),
            Committed::ConflictCopy(_) => Committed::ConflictCopy(file),
        })
    }

    /// File moi ghep tu cac chunk `hashes` theo luong (khong giu ca file trong bo
    /// nho): quota, disk theo placement, kiem checksum, hang `files`.
    async fn create_file(
        user_id: u64,
        negotiation: &Negotiation,
        name: &str,
        hashes: &[String],
    ) -> Result<File, SyncError> {
        let (folder_id, size) = (negotiation.folder_id, negotiation.size);
        if let Some(exceeded) = QuotaService::check_upload_in(user_id, folder_id, size).await? {
            return Err(SyncError::QuotaExceeded(exceeded));
        }
        let target = file_disk::choose_target(folder_id, u64::try_from(size).unwrap_or(0), name).await?;
        let disk_id = target.disk_id;
        let path = format!("files/{}", target.stored_name);
        let hasher = Arc::new(Mutex::new(Sha256::new()));
        target
            .disk
            .write_stream(&path, chunks_stream(hashes.to_vec(), Arc::clone(&hasher)))
            .await?;
        let checksum = {
            let hasher = hasher
                .lock()
                .map_err(|_| laravel::Error::msg("checksum hasher poisoned"))?;
            hex::encode(hasher.clone().finalize())
        };
        if negotiation
            .checksum_sha256
            .as_ref()
            .is_some_and(|expected| *expected != checksum)
        {
            let _ = file_disk::delete(disk_id, &path).await;
            return Err(checksum_mismatch());
        }
        let (name, file_type) = (name.to_string(), file_type_for_name(name).to_string());
        let stored_path = path.clone();
        let created = db::transaction(async |_tx| {
            QuotaService::adjust_in(user_id, folder_id, size).await?;
            create!(File {
                name: Some(name),
                path: Some(stored_path),
                file_type: file_type,
                size: size.to_string(),
                folder_id: folder_id,
                user_id: user_id,
                disk_id: disk_id,
                checksum_sha256: Some(checksum),
            })
            .await
        })
        .await;
        match created {
            Ok(file) => Ok(file),
            Err(err) => {
                let _ = file_disk::delete(disk_id, &path).await;
                Err(err.into())
            }
        }
    }

    /// Thay manifest hien tai cua file (trong transaction): tra tham chieu cu,
    /// giu tham chieu moi.
    async fn set_current_manifest(file_id: u64, chunks: &[ChunkRef]) -> laravel::Result<()> {
        FileVersionService::release_current_manifest(file_id).await?;
        for (index, chunk) in chunks.iter().enumerate() {
            let index = index as i64;
            let (hash, size) = (&chunk.hash, chunk.size);
            db::query!(
                "INSERT INTO file_chunks (file_id, chunk_index, chunk_hash, chunk_size) \
                 VALUES ({file_id}, {index}, {hash}, {size})"
            )
            .insert()
            .await?;
        }
        let hashes: Vec<String> = chunks.iter().map(|chunk| chunk.hash.clone()).collect();
        ChunkStore::retain(&hashes)
            .await
            .map_err(|err| laravel::Error::msg(err.to_string()))
    }

    /// Manifest cua noi dung hien tai (`version = None`) hoac cua phien ban cu.
    /// Noi dung chua co manifest (upload thuong) duoc chia ngay luc nay.
    pub async fn manifest(file: &File, version: Option<i64>) -> Result<Manifest, SyncError> {
        let file_id = file.id;
        let Some(number) = version else {
            let mut rows = Self::current_chunk_rows(file_id).await?;
            let path = file.path.clone().filter(|p| !p.is_empty() && file.file_type != "link");
            if rows.is_empty()
                && let Some(path) = path
            {
                let bytes = file_disk::get(file.disk_id, &path).await?;
                let mut chunks = Vec::new();
                for piece in chunk_store::split(&bytes) {
                    let blob = ChunkStore::put(file.disk_id, piece).await?;
                    chunks.push(ChunkRef {
                        hash: blob.hash,
                        size: blob.size,
                    });
                }
                let checksum = hash_content(&bytes);
                db::transaction(async |_tx| {
                    Self::set_current_manifest(file_id, &chunks).await?;
                    db::query!("UPDATE files SET checksum_sha256 = {checksum} WHERE id = {file_id}")
                        .update()
                        .await?;
                    Ok(())
                })
                .await?;
                rows = Self::current_chunk_rows(file_id).await?;
            }
            let chunks = rows_to_chunks(&rows)?;
            let checksum = db::query!("SELECT checksum_sha256 FROM files WHERE id = {file_id}")
                .scalar::<Option<String>>()
                .await?
                .flatten()
                .unwrap_or_else(|| hash_content(b""));
            let version = db::query!("SELECT version FROM files WHERE id = {file_id}")
                .scalar::<i64>()
                .await?
                .unwrap_or(file.version);
            return Ok(Manifest {
                file_id,
                version,
                checksum_sha256: checksum,
                size: chunks.iter().map(|chunk| chunk.size).sum(),
                chunks,
            });
        };

        let mut stored = FileVersionService::find(file_id, number)
            .await?
            .ok_or(SyncError::NotFound)?;
        if !stored.chunked {
            FileVersionService::convert_to_chunks(file.disk_id, &stored).await?;
            stored = FileVersionService::find(file_id, number)
                .await?
                .ok_or(SyncError::NotFound)?;
        }
        let version_id = stored.id;
        let rows = db::query!(
            "SELECT chunk_hash, chunk_size FROM version_chunks WHERE file_version_id = {version_id} ORDER BY chunk_index"
        )
        .select()
        .await?;
        let chunks = rows_to_chunks(&rows)?;
        Ok(Manifest {
            file_id,
            version: stored.version_number,
            checksum_sha256: stored.content_hash,
            size: chunks.iter().map(|chunk| chunk.size).sum(),
            chunks,
        })
    }

    async fn current_chunk_rows(file_id: u64) -> laravel::Result<Vec<db::Row>> {
        db::query!("SELECT chunk_hash, chunk_size FROM file_chunks WHERE file_id = {file_id} ORDER BY chunk_index")
            .select()
            .await
    }

    /// Bytes cua chunk neu user doc duoc no; khong thi `NotFound` (khong lo
    /// chunk co ton tai hay khong).
    pub async fn read_chunk(user: &User, hash: &str) -> Result<Bytes, SyncError> {
        if !is_valid_hash(hash) {
            return Err(SyncError::NotFound);
        }
        let hashes = vec![hash.to_string()];
        if !Self::owned_hashes(user, &hashes).await?.contains(hash) {
            return Err(SyncError::NotFound);
        }
        Ok(ChunkStore::get(hash).await?)
    }
}
