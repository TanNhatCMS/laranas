//! Chunk store dia chi hoa theo noi dung (docs/ke-hoach-delta-sync.md, P1).
//!
//! - Moi chunk la mot object bat bien `chunks/{h[0..2]}/{h[2..4]}/{hash}` tren
//!   disk cua no, kem mot hang `blobs` khoa theo SHA-256 cua bytes goc.
//! - Ghi object TRUOC, hang DB sau: object mo coi (chua co hang) se duoc GC
//!   don; hang khong bao gio tro toi object chua ghi.
//! - `retain`/`release` doi `ref_count` va phai chay trong transaction cua
//!   thao tac tao/xoa `version_chunks`. Blob moi sinh ra da mo coi
//!   (`ref_count = 0`, `orphaned_at` = luc ghi) cho toi khi duoc `retain`; ve 0
//!   thi dat lai `orphaned_at`. Blob chi bi xoa boi GC sau khoang an han
//!   (`services::chunk_gc`, P6).
//! - Object duoc nen zstd khi nho hon it nhat 10 % (`encoding = 'zstd'`);
//!   hash, `size` va moi API van theo bytes goc.
use std::collections::HashSet;

use laravel::db;
use laravel::storage::Bytes;
use laravel::time::Timestamp;

use crate::services::file_disk;
use crate::services::file_versions::hash_content;
use crate::services::storage::StorageError;

/// Kich thuoc toi da cua mot chunk (8 MiB).
pub const MAX_CHUNK_BYTES: usize = 8 * 1024 * 1024;

/// Server tu cat noi dung (vd phien ban cu) thanh chunk co dinh 4 MiB.
pub const SERVER_CHUNK_BYTES: usize = 4 * 1024 * 1024;

pub const ENCODING_IDENTITY: &str = "identity";
pub const ENCODING_ZSTD: &str = "zstd";
const ZSTD_LEVEL: i32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blob {
    pub hash: String,
    pub size: i64,
    pub disk_id: Option<u64>,
    pub storage_path: String,
    pub encoding: String,
    pub ref_count: i64,
    pub orphaned_at: Option<Timestamp>,
    pub last_read_at: Option<Timestamp>,
}

#[derive(Debug, thiserror::Error)]
pub enum ChunkError {
    #[error("chunk is empty")]
    Empty,
    #[error("chunk is {size} bytes, the limit is {max}")]
    TooLarge { size: usize, max: usize },
    #[error("invalid chunk hash")]
    InvalidHash,
    #[error("chunk {0} not found")]
    NotFound(String),
    /// Bytes tren disk khong con khop hash (object hong hoac bi sua).
    #[error("chunk {0} is corrupted")]
    HashMismatch(String),
    #[error(transparent)]
    Storage(StorageError),
    #[error("{0}")]
    Db(laravel::Error),
}

impl From<StorageError> for ChunkError {
    fn from(err: StorageError) -> Self {
        match err {
            StorageError::Other(inner) => Self::Db(inner),
            other => Self::Storage(other),
        }
    }
}

impl From<laravel::Error> for ChunkError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

/// SHA-256 hex thuong, dung 64 ky tu.
pub fn is_valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Duong dan object cua chunk; hai cap thu muc de khong don mot thu muc
/// hang trieu file tren disk `local`.
pub fn chunk_path(hash: &str) -> String {
    format!("chunks/{}/{}/{hash}", &hash[0..2], &hash[2..4])
}

pub fn check_size(size: usize) -> Result<(), ChunkError> {
    match size {
        0 => Err(ChunkError::Empty),
        size if size > MAX_CHUNK_BYTES => Err(ChunkError::TooLarge {
            size,
            max: MAX_CHUNK_BYTES,
        }),
        _ => Ok(()),
    }
}

/// Cat `bytes` thanh cac doan `SERVER_CHUNK_BYTES` (doan cuoi ngan hon);
/// noi dung rong cho danh sach rong. Khong sao chep bytes.
pub fn split(bytes: &Bytes) -> Vec<Bytes> {
    (0..bytes.len())
        .step_by(SERVER_CHUNK_BYTES)
        .map(|start| bytes.slice(start..(start + SERVER_CHUNK_BYTES).min(bytes.len())))
        .collect()
}

/// Bytes luu tren disk cho `bytes`: ban nen zstd neu nho hon it nhat 10 %,
/// nguoc lai chinh `bytes`. Tra kem `encoding`.
pub fn encode(bytes: &Bytes) -> (Bytes, &'static str) {
    match zstd::bulk::compress(bytes, ZSTD_LEVEL) {
        Ok(packed) if packed.len() * 10 <= bytes.len() * 9 => (Bytes::from(packed), ENCODING_ZSTD),
        _ => (bytes.clone(), ENCODING_IDENTITY),
    }
}

fn encode_as(bytes: &Bytes, encoding: &str) -> Bytes {
    match encoding {
        ENCODING_ZSTD => zstd::bulk::compress(bytes, ZSTD_LEVEL)
            .map(Bytes::from)
            .unwrap_or_else(|_| bytes.clone()),
        _ => bytes.clone(),
    }
}

/// Bytes goc tu bytes luu tren disk; `None` khi giai nen hong.
pub fn decode(stored: Bytes, encoding: &str) -> Option<Bytes> {
    match encoding {
        ENCODING_ZSTD => zstd::bulk::decompress(&stored, MAX_CHUNK_BYTES).ok().map(Bytes::from),
        _ => Some(stored),
    }
}

fn row_to_blob(row: &db::Row) -> laravel::Result<Blob> {
    Ok(Blob {
        hash: row.try_get("hash")?,
        size: row.try_get("size")?,
        disk_id: row.try_get("disk_id")?,
        storage_path: row.try_get("storage_path")?,
        encoding: row.try_get("encoding")?,
        ref_count: row.try_get("ref_count")?,
        orphaned_at: row.try_get("orphaned_at")?,
        last_read_at: row.try_get("last_read_at")?,
    })
}

fn is_not_found(err: &laravel::Error) -> bool {
    err.type_name().ends_with("NotFound")
}

pub struct ChunkStore;

impl ChunkStore {
    pub async fn find(hash: &str) -> laravel::Result<Option<Blob>> {
        let row = db::query!(
            "SELECT hash, size, disk_id, storage_path, encoding, ref_count, orphaned_at, last_read_at \
             FROM blobs WHERE hash = {hash}"
        )
        .select_one()
        .await?;
        row.as_ref().map(row_to_blob).transpose()
    }

    /// Cac hash trong `hashes` da co trong store.
    pub async fn existing(hashes: &[String]) -> laravel::Result<HashSet<String>> {
        if hashes.is_empty() {
            return Ok(HashSet::new());
        }
        let rows = db::query!("SELECT hash FROM blobs WHERE hash IN ({...hashes})")
            .select()
            .await?;
        rows.iter().map(|row| row.try_get::<String>("hash")).collect()
    }

    /// Luu chunk (idempotent). Blob da co thi khong ghi lai, tru khi object
    /// cua no bi mat (tu chua lanh). Blob moi nam tren `disk_id`.
    pub async fn put(disk_id: Option<u64>, bytes: Bytes) -> Result<Blob, ChunkError> {
        check_size(bytes.len())?;
        let hash = hash_content(&bytes);

        if let Some(existing) = Self::find(&hash).await? {
            let disk = file_disk::disk_for(existing.disk_id).await?;
            if !disk.exists(&existing.storage_path).await? {
                let stored = encode_as(&bytes, &existing.encoding);
                file_disk::put(existing.disk_id, &existing.storage_path, stored).await?;
            }
            return Ok(existing);
        }

        let path = chunk_path(&hash);
        let size = bytes.len() as i64;
        let (stored, encoding) = encode(&bytes);
        file_disk::put(disk_id, &path, stored).await?;
        let now: Timestamp = laravel::now().into();
        let inserted = db::query!(
            "INSERT INTO blobs (hash, size, disk_id, storage_path, encoding, orphaned_at, created_at, updated_at) \
             VALUES ({hash}, {size}, {disk_id}, {path}, {encoding}, {now}, {now}, {now}) ON CONFLICT (hash) DO NOTHING"
        )
        .update()
        .await?;

        let blob = Self::find(&hash)
            .await?
            .ok_or_else(|| ChunkError::NotFound(hash.clone()))?;
        // Thua cuoc dua ghi tren disk khac: object cua minh la ban thua.
        if inserted == 0 && blob.disk_id != disk_id {
            let _ = file_disk::delete(disk_id, &path).await;
        }
        Ok(blob)
    }

    /// Doc chunk va kiem lai hash; cap nhat `last_read_at` (cho phan tang lanh).
    pub async fn get(hash: &str) -> Result<Bytes, ChunkError> {
        if !is_valid_hash(hash) {
            return Err(ChunkError::InvalidHash);
        }
        let blob = Self::find(hash)
            .await?
            .ok_or_else(|| ChunkError::NotFound(hash.to_string()))?;
        let stored = match file_disk::get(blob.disk_id, &blob.storage_path).await {
            Ok(bytes) => bytes,
            Err(StorageError::Other(err)) if is_not_found(&err) => return Err(ChunkError::NotFound(blob.hash)),
            Err(err) => return Err(err.into()),
        };
        let Some(bytes) = decode(stored, &blob.encoding).filter(|bytes| hash_content(bytes) == blob.hash) else {
            return Err(ChunkError::HashMismatch(blob.hash));
        };
        let now: Timestamp = laravel::now().into();
        db::query!("UPDATE blobs SET last_read_at = {now} WHERE hash = {hash}")
            .update()
            .await?;
        Ok(bytes)
    }

    /// Tang `ref_count` mot lan cho moi phan tu (hash lap lai thi tang nhieu
    /// lan, khop so hang `version_chunks`). Hash chua co tra `NotFound`.
    pub async fn retain(hashes: &[String]) -> Result<(), ChunkError> {
        let now: Timestamp = laravel::now().into();
        for hash in hashes {
            let updated = db::query!(
                "UPDATE blobs SET ref_count = ref_count + 1, orphaned_at = NULL, updated_at = {now} \
                 WHERE hash = {hash}"
            )
            .update()
            .await?;
            if updated == 0 {
                return Err(ChunkError::NotFound(hash.clone()));
            }
        }
        Ok(())
    }

    /// Giam `ref_count` (khong xuong duoi 0); ve 0 thi dat `orphaned_at`.
    pub async fn release(hashes: &[String]) -> laravel::Result<()> {
        let now: Timestamp = laravel::now().into();
        for hash in hashes {
            db::query!(
                "UPDATE blobs SET \
                 ref_count = CASE WHEN ref_count > 0 THEN ref_count - 1 ELSE 0 END, \
                 orphaned_at = CASE WHEN ref_count <= 1 THEN {now} ELSE NULL END, \
                 updated_at = {now} \
                 WHERE hash = {hash}"
            )
            .update()
            .await?;
        }
        Ok(())
    }
}
