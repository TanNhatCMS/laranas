//! Upload chia manh co the tiep tuc (Req 11.1-11.7, 11.10).
//!
//! - `init`: tao `upload_sessions` (kiem tra quota, Req 11.1); tra id + part size.
//!   Kich thuoc toi da cua mot lan upload chia manh chi bi chan boi quota con
//!   lai cua user, KHONG phu thuoc `UPLOAD_MAX_SIZE_MB` (Req 11.7). `dav_key`
//!   gan phien voi URL `uploads/{user}/{key}` cua WebDAV kieu Nextcloud
//!   (docs/spec-nextcloud-compat.md NC-7); phien cua API LaraNAS truyen `None`.
//! - `put_part`: moi chi so manh co dung mot object co dinh
//!   `uploads/{session}/{index}` (ghi de) va dung mot hang
//!   `upload_session_parts` (upsert theo unique (session, index)), nen gui lai
//!   la thay the, khong tao ban sao (Req 11.2, 11.10).
//! - `status`: tra danh sach chi so manh da nhan de client tiep tuc (Req 11.5).
//! - `complete`: ghep manh theo thu tu chi so, kiem tra tong kich thuoc bang
//!   `declared_size`, tao file, xoa manh tam (Req 11.3). Thieu manh hoac lech
//!   kich thuoc -> loi co chi tiet (handler tra 422) va GIU nguyen phien
//!   (Req 11.4).
//! - `cancel`: huy phien dang chay theo yeu cau (DELETE uploads/{user}/{key});
//!   phien da xong hoac da het han la khong co gi de huy.
//! - `expire_inactive`: phien khong hoat dong 24 gio bi danh dau `expired` va
//!   xoa manh tam (Req 11.6); chay boi `UploadSessionExpiryJob`.
//!
//! Quota: `complete` goi `QuotaService::adjust` TRUOC khi tao hang `files`,
//! trong cung transaction (Req 8.4).
//!
//! Kiem tra quyen tren folder (create/update) la viec cua handler (task 11.2);
//! service chi bao dam phien thuoc ve `user_id` duoc truyen vao.
use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::storage::{self, Bytes};
use laravel::stream::{TryStreamExt, try_stream};
use laravel::time::{Timestamp, ToSpan};

use crate::models::{File, Folder, UploadSession};
use crate::services::file_disk;
use crate::services::file_versions::{FileVersionService, VersionError};
use crate::services::quota::{QuotaExceeded, QuotaService};
use crate::services::storage::{self as storage_service, StorageError};
use crate::services::trash_purge::Clock;

/// Kich thuoc moi manh server de nghi cho client (5 MiB).
pub const DEFAULT_PART_SIZE: i64 = 5 * 1024 * 1024;

/// Phien khong hoat dong qua so gio nay thi het han (Req 11.6).
pub const SESSION_EXPIRY_HOURS: i64 = 24;

pub const STATUS_IN_PROGRESS: &str = "in_progress";
pub const STATUS_COMPLETED: &str = "completed";
pub const STATUS_EXPIRED: &str = "expired";

/// Gioi han doc vao bo nho khi phai ghi de file co san (`FileVersionService`
/// doc object qua `read_object`, gioi han 64 MiB).
const REPLACE_MAX_BYTES: i64 = 64 * 1024 * 1024;

#[derive(Debug)]
pub enum UploadError {
    /// Phien khong ton tai hoac khong thuoc user (handler: 404).
    NotFound,
    /// Folder dich khong ton tai / da vao thung rac (handler: 404).
    FolderNotFound,
    /// Du lieu khong hop le: ten rong, size <= 0, chi so manh ngoai khoang,
    /// manh sai kich thuoc (handler: 422/400).
    Invalid(String),
    /// Phien da `completed` hoac `expired`, khong nhan them manh (handler: 409/410).
    NotActive(String),
    /// Vuot quota (handler: 413).
    QuotaExceeded(QuotaExceeded),
    /// Thieu manh (handler: 422, liet ke chi so). Phien duoc giu nguyen.
    MissingParts(Vec<i64>),
    /// Tong kich thuoc cac manh khac `declared_size` (handler: 422). Phien duoc giu nguyen.
    SizeMismatch {
        declared: i64,
        actual: i64,
    },
    /// File dich da ton tai va qua lon de ghi de qua `FileVersionService`.
    ReplaceTooLarge,
    /// Loi tu dich vu phien ban khi ghi de file co san.
    Version(VersionError),
    /// Disk dich khong ghi duoc (503/507).
    Storage(StorageError),
    Db(laravel::Error),
}

impl From<StorageError> for UploadError {
    fn from(err: StorageError) -> Self {
        match err {
            StorageError::Other(inner) => Self::Db(inner),
            other => Self::Storage(other),
        }
    }
}

impl From<laravel::Error> for UploadError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

impl From<VersionError> for UploadError {
    fn from(err: VersionError) -> Self {
        Self::Version(err)
    }
}

/// Ket qua `init`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitializedSession {
    pub session_id: u64,
    pub part_size: i64,
    pub part_count: i64,
}

/// Trang thai phien kem chi so manh da nhan (tang dan).
#[derive(Debug, Clone)]
pub struct SessionStatus {
    pub session: UploadSession,
    pub received_parts: Vec<i64>,
    pub part_count: i64,
}

/// Ket qua `complete`: file moi, hoac file co san bi ghi de (Req 11.9, 7).
#[derive(Debug)]
pub enum Completed {
    Created(File),
    Replaced(File),
}

impl Completed {
    pub fn file(&self) -> &File {
        match self {
            Self::Created(file) | Self::Replaced(file) => file,
        }
    }
}

/// So manh can co: ceil(declared / part_size).
pub fn part_count(declared_size: i64, part_size: i64) -> i64 {
    if declared_size <= 0 || part_size <= 0 {
        return 0;
    }
    (declared_size + part_size - 1) / part_size
}

/// Kich thuoc dung cua manh `index`: `part_size`, tru manh cuoi la phan du.
pub fn expected_part_size(declared_size: i64, part_size: i64, index: i64) -> i64 {
    let count = part_count(declared_size, part_size);
    if index + 1 == count {
        declared_size - (count - 1) * part_size
    } else {
        part_size
    }
}

/// Chi so trong `0..count` chua co trong `present` (tang dan).
pub fn missing_indexes(present: &[i64], count: i64) -> Vec<i64> {
    (0..count).filter(|index| !present.contains(index)).collect()
}

/// Object luu manh tam. Duong dan co dinh theo (phien, chi so) nen gui lai
/// manh ghi de len cung object (Req 11.10).
pub fn part_storage_path(session_id: u64, index: i64) -> String {
    format!("uploads/{session_id}/{index}")
}

fn assembled_storage_path(session_id: u64) -> String {
    format!("uploads/{session_id}/assembled")
}

/// Loai file theo duoi ten (khong co MIME that khi ghep manh). Cung bang
/// phan loai voi `determine_file_type` (image/video/audio/document/file).
pub fn file_type_for_name(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "svg" | "webp" => "image",
        "mp4" | "ogg" | "webm" => "video",
        "mp3" | "wav" => "audio",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "zip" | "7z" | "tar" | "gz" => "document",
        _ => "file",
    }
}

/// Noi cac manh `0..count` thanh mot luong byte duy nhat, doc tung manh khi
/// duoc keo (khong giu ca file trong bo nho).
fn parts_stream(
    disk: storage::Disk,
    session_id: u64,
    count: i64,
) -> impl laravel::stream::Stream<Item = Result<Bytes, laravel::Error>> + Send + 'static {
    try_stream! {
        for index in 0..count {
            let mut part = disk.read_stream(&part_storage_path(session_id, index)).await?;
            while let Some(chunk) = part.stream.try_next().await? {
                yield chunk;
            }
        }
    }
}

fn is_not_found(err: &laravel::Error) -> bool {
    err.type_name().ends_with("NotFound")
}

fn now_ts() -> Timestamp {
    laravel::now().into()
}

pub struct UploadSessionService;

impl UploadSessionService {
    /// Tao phien (Req 11.1). `declared_size` phai > 0, folder dich phai con
    /// song, quota con lai phai du (khong ghi gi truoc khi qua kiem tra).
    /// `dav_key` la khoa `uploads/{user}/{key}` cua WebDAV kieu Nextcloud.
    pub async fn init(
        user_id: u64,
        folder_id: u64,
        file_name: &str,
        declared_size: i64,
        dav_key: Option<&str>,
    ) -> Result<InitializedSession, UploadError> {
        let file_name = file_name.trim();
        if file_name.is_empty() {
            return Err(UploadError::Invalid("File name is required".into()));
        }
        if declared_size <= 0 {
            return Err(UploadError::Invalid("File size must be greater than zero".into()));
        }
        if Folder::find_alive(folder_id).await?.is_none() {
            return Err(UploadError::FolderNotFound);
        }
        if let Some(exceeded) = QuotaService::check_upload_in(user_id, folder_id, declared_size).await? {
            return Err(UploadError::QuotaExceeded(exceeded));
        }

        let part_size = DEFAULT_PART_SIZE;
        let session: UploadSession = create!(UploadSession {
            user_id: user_id,
            folder_id: folder_id,
            file_name: file_name.to_string(),
            declared_size: declared_size,
            part_size: part_size,
            status: STATUS_IN_PROGRESS.to_string(),
            last_activity_at: now_ts(),
            dav_key: dav_key.map(str::to_string),
        })
        .await?;
        Ok(InitializedSession {
            session_id: session.id,
            part_size,
            part_count: part_count(declared_size, part_size),
        })
    }

    /// Phien cua user (None neu khong co / khong thuoc user).
    async fn find_owned(session_id: u64, user_id: u64) -> laravel::Result<Option<UploadSession>> {
        UploadSession::query()
            .filter(UploadSession::id.eq(session_id) & UploadSession::user_id.eq(user_id))
            .first()
            .await
    }

    /// Chi so manh da nhan cua phien (tang dan), dung cho PROPFIND `uploads`.
    pub async fn received_indexes(session_id: u64) -> laravel::Result<Vec<i64>> {
        let rows = db::query!(
            "SELECT part_index FROM upload_session_parts WHERE upload_session_id = {session_id} ORDER BY part_index"
        )
        .select()
        .await?;
        rows.iter().map(|row| row.try_get::<i64>("part_index")).collect()
    }

    async fn touch(session_id: u64) -> laravel::Result<()> {
        let now = now_ts();
        db::table("upload_sessions")
            .filter(col("id").eq(session_id))
            .update(values! { last_activity_at: now, updated_at: now })
            .await?;
        Ok(())
    }

    /// Luu mot manh (Req 11.2, 11.10). Gui lai cung chi so thay the manh cu,
    /// khong loi; luon dung mot ban luu cho moi chi so.
    pub async fn put_part(session_id: u64, user_id: u64, index: i64, content: Bytes) -> Result<(), UploadError> {
        let session = Self::find_owned(session_id, user_id)
            .await?
            .ok_or(UploadError::NotFound)?;
        if session.status != STATUS_IN_PROGRESS {
            return Err(UploadError::NotActive(format!("Upload session is {}", session.status)));
        }
        let count = part_count(session.declared_size, session.part_size);
        if index < 0 || index >= count {
            return Err(UploadError::Invalid(format!(
                "Part index {index} is out of range 0..{}",
                count.saturating_sub(1)
            )));
        }
        let expected = expected_part_size(session.declared_size, session.part_size, index);
        if content.len() as i64 != expected {
            return Err(UploadError::Invalid(format!(
                "Part {index} must be {expected} bytes, got {}",
                content.len()
            )));
        }

        let path = part_storage_path(session_id, index);
        // Ghi de object co dinh truoc, roi upsert hang: loi giua chung chi de
        // lai object ma `status` chua bao la da nhan (client gui lai).
        storage::put(&path, content).await?;
        db::query!(
            "INSERT INTO upload_session_parts (upload_session_id, part_index, temp_path, created_at) \
             VALUES ({session_id}, {index}, {path}, CURRENT_TIMESTAMP) \
             ON CONFLICT (upload_session_id, part_index) \
             DO UPDATE SET temp_path = excluded.temp_path, created_at = CURRENT_TIMESTAMP"
        )
        .insert()
        .await?;
        Self::touch(session_id).await?;
        Ok(())
    }

    /// Truy van phien de tiep tuc (Req 11.5). Phien `expired`/`completed`
    /// van tra duoc (kem `status`) de client biet phai tao phien moi.
    pub async fn status(session_id: u64, user_id: u64) -> Result<SessionStatus, UploadError> {
        let session = Self::find_owned(session_id, user_id)
            .await?
            .ok_or(UploadError::NotFound)?;
        let received_parts = Self::received_indexes(session_id).await?;
        let part_count = part_count(session.declared_size, session.part_size);
        Ok(SessionStatus {
            session,
            received_parts,
            part_count,
        })
    }

    /// Kich thuoc thuc cua manh da luu; `None` neu object mat.
    async fn stored_part_size(path: &str) -> laravel::Result<Option<i64>> {
        match storage::size(path).await {
            Ok(size) => Ok(Some(i64::try_from(size).unwrap_or(i64::MAX))),
            Err(err) if is_not_found(&err) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Ghep manh thanh file (Req 11.3, 11.4, 11.9). Moi loi truoc buoc tao
    /// file giu nguyen phien va cac manh. `versions_limit` la
    /// `UploadConfig::max_file_versions` (dung khi ghi de file co san).
    pub async fn complete(session_id: u64, user_id: u64, versions_limit: usize) -> Result<Completed, UploadError> {
        let session = Self::find_owned(session_id, user_id)
            .await?
            .ok_or(UploadError::NotFound)?;
        if session.status != STATUS_IN_PROGRESS {
            return Err(UploadError::NotActive(format!("Upload session is {}", session.status)));
        }
        let count = part_count(session.declared_size, session.part_size);

        // 1. Du manh? Hang DB co nhung object mat thi coi nhu thieu.
        let received = Self::received_indexes(session_id).await?;
        let mut present = Vec::with_capacity(received.len());
        let mut actual: i64 = 0;
        for index in received.iter().copied().filter(|index| (0..count).contains(index)) {
            if let Some(size) = Self::stored_part_size(&part_storage_path(session_id, index)).await? {
                present.push(index);
                actual = actual.saturating_add(size);
            }
        }
        let missing = missing_indexes(&present, count);
        if !missing.is_empty() {
            return Err(UploadError::MissingParts(missing));
        }
        // 2. Tong kich thuoc phai bang kich thuoc khai bao.
        if actual != session.declared_size {
            return Err(UploadError::SizeMismatch {
                declared: session.declared_size,
                actual,
            });
        }

        // 3. Trung ten trong folder dich -> ghi de, giu ban cu thanh File_Version.
        let folder_id = session.folder_id;
        let name = session.file_name.clone();
        let existing = File::query()
            .filter(File::deleted_at.is_null() & File::name.eq(name.as_str()) & File::folder_id.eq(folder_id))
            .first()
            .await?;
        let completed = match existing {
            Some(existing) => Self::complete_replace(&session, &existing, count, versions_limit).await?,
            None => Self::complete_create(&session, count).await?,
        };

        // 4. Xoa manh tam (object va hang) sau khi file da duoc tao.
        Self::delete_parts(session_id, count).await;
        Ok(completed)
    }

    /// Ghep manh vao mot object tam, theo thu tu chi so, bang luong (khong
    /// doc ca file vao bo nho). Tra duong dan object.
    async fn assemble_to(session_id: u64, count: i64, destination: &str) -> laravel::Result<()> {
        let disk = crate::services::disk_registry::DiskHandle::Framework(storage::default_disk()?);
        Self::assemble_on(&disk, session_id, count, destination).await
    }

    /// Nhu `assemble_to` nhung ghi vao `target`; manh tam luon nam o Default_Disk.
    async fn assemble_on(
        target: &crate::services::disk_registry::DiskHandle,
        session_id: u64,
        count: i64,
        destination: &str,
    ) -> laravel::Result<()> {
        let parts = storage::default_disk()?;
        target
            .write_stream(destination, parts_stream(parts, session_id, count))
            .await
    }

    async fn complete_create(session: &UploadSession, count: i64) -> Result<Completed, UploadError> {
        let user_id = session.user_id;
        // Quota co the da doi tu luc init (upload khac cung luc).
        if let Some(exceeded) = QuotaService::check_upload_in(user_id, session.folder_id, session.declared_size).await?
        {
            return Err(UploadError::QuotaExceeded(exceeded));
        }
        // Chon disk theo Placement_Rule; kiem tra ghi duoc TRUOC khi ghep (Req 4.6, 4.7).
        let size_u64 = u64::try_from(session.declared_size).unwrap_or(0);
        let target = file_disk::choose_target(session.folder_id, size_u64, &session.file_name).await?;
        let disk_id = target.disk_id;
        let path = format!("files/{}", target.stored_name);
        Self::assemble_on(&target.disk, session.id, count, &path).await?;

        let session_id = session.id;
        let size = session.declared_size;
        let folder_id = session.folder_id;
        let name = session.file_name.clone();
        let file_type = file_type_for_name(&name).to_string();
        let stored_path = path.clone();
        let created = db::transaction(async |_tx| {
            QuotaService::adjust_in(user_id, folder_id, size).await?;
            let file: File = create!(File {
                name: Some(name),
                path: Some(stored_path),
                file_type: file_type,
                size: size,
                folder_id: folder_id,
                user_id: user_id,
                disk_id: disk_id,
            })
            .await?;
            Self::set_status(session_id, STATUS_COMPLETED).await?;
            Ok(file)
        })
        .await;
        match created {
            Ok(file) => Ok(Completed::Created(file)),
            Err(err) => {
                // Khong de object mo coi khi them hang that bai.
                if let Err(cleanup) = file_disk::delete(disk_id, &path).await {
                    tracing::warn!(path = path.as_str(), error = %cleanup, "could not delete assembled upload after failure");
                }
                Err(err.into())
            }
        }
    }

    async fn complete_replace(
        session: &UploadSession,
        existing: &File,
        count: i64,
        versions_limit: usize,
    ) -> Result<Completed, UploadError> {
        if session.declared_size > REPLACE_MAX_BYTES {
            return Err(UploadError::ReplaceTooLarge);
        }
        let temp = assembled_storage_path(session.id);
        Self::assemble_to(session.id, count, &temp).await?;
        let result = async {
            let bytes = storage_service::read_object(&temp).await?;
            FileVersionService::replace(existing, bytes, session.user_id, versions_limit).await
        }
        .await;
        if let Err(cleanup) = storage_service::delete_object(&temp).await {
            tracing::warn!(path = temp.as_str(), error = %cleanup, "could not delete assembled upload");
        }
        let file = result?;
        Self::set_status(session.id, STATUS_COMPLETED).await?;
        Ok(Completed::Replaced(file))
    }

    async fn set_status(session_id: u64, status: &str) -> laravel::Result<()> {
        let now = now_ts();
        db::table("upload_sessions")
            .filter(col("id").eq(session_id))
            .update(values! { status: status.to_string(), updated_at: now })
            .await?;
        Ok(())
    }

    /// Xoa object manh tam va hang `upload_session_parts`. Loi chi duoc ghi log.
    async fn delete_parts(session_id: u64, count: i64) {
        for index in 0..count {
            let path = part_storage_path(session_id, index);
            if let Err(err) = storage_service::delete_object(&path).await {
                tracing::warn!(path = path.as_str(), error = %err, "could not delete temporary upload part");
            }
        }
        let _ = storage_service::delete_object(&assembled_storage_path(session_id)).await;
        if let Err(err) = db::query!("DELETE FROM upload_session_parts WHERE upload_session_id = {session_id}")
            .update()
            .await
        {
            tracing::warn!(session_id, error = %err, "could not delete upload part rows");
        }
    }

    /// Het han mot phien: xoa manh tam, danh dau `expired` (Req 11.6).
    async fn expire_session(session: &UploadSession) -> laravel::Result<()> {
        let count = part_count(session.declared_size, session.part_size);
        Self::delete_parts(session.id, count).await;
        Self::set_status(session.id, STATUS_EXPIRED).await
    }

    /// Huy phien theo yeu cau cua client (`DELETE uploads/{user}/{key}`, NC-7):
    /// xoa manh tam va danh dau `expired`. Phien da `completed`/`expired` khong
    /// co gi de huy — coi nhu da huy (idempotent).
    pub async fn cancel(session_id: u64, user_id: u64) -> Result<(), UploadError> {
        let session = Self::find_owned(session_id, user_id)
            .await?
            .ok_or(UploadError::NotFound)?;
        if session.status == STATUS_IN_PROGRESS {
            Self::expire_session(&session).await?;
        }
        Ok(())
    }

    /// Het han moi phien `in_progress` khong hoat dong qua 24 gio tinh tu
    /// `clock.now()`. Loi o mot phien chi duoc ghi log, vong lap di tiep.
    /// Tra id cac phien da het han.
    pub async fn expire_inactive(clock: &dyn Clock) -> laravel::Result<Vec<u64>> {
        let cutoff = clock
            .now()
            .checked_sub((SESSION_EXPIRY_HOURS).hours())
            .map_err(|err| laravel::Error::msg(format!("cannot compute upload expiry cutoff: {err}")))?;
        let stale = UploadSession::query()
            .filter(UploadSession::status.eq(STATUS_IN_PROGRESS) & UploadSession::last_activity_at.lt(cutoff))
            .order_by(UploadSession::id)
            .get()
            .await?;
        let mut expired = Vec::new();
        for session in &stale {
            match Self::expire_session(session).await {
                Ok(()) => expired.push(session.id),
                Err(err) => {
                    tracing::error!(session_id = session.id, error = %err, "could not expire upload session {}", session.id);
                }
            }
        }
        tracing::info!(expired = expired.len(), "upload session expiry finished");
        Ok(expired)
    }
}
