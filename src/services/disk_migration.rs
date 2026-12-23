//! Di chuyen du lieu giua hai Storage_Disk (Req 5.1-5.11).
//!
//! - Moi file: copy sang dich, doc lai ban dich va so SHA-256 voi ban nguon,
//!   chi khi khop moi doi `files.disk_id` roi xoa ban nguon. Truoc khi doi
//!   `disk_id`, moi lan doc van vao nguon (Req 5.5).
//! - Hash lech: xoa ban dich, giu nguon, `failed_files += 1`, ghi activity log.
//! - Chay lai chi xu ly file con o nguon (file da o dich khong con khop bo loc
//!   nguon), nen khong bi dem lai (Req 5.6).
//! - Phien ban (`versions/{file}/{n}`) nam tren disk cua file nen duoc di chuyen
//!   cung: chi khi file chinh va moi phien ban deu khop hash moi doi `disk_id`.
//! - Thumbnail nam tren nguon di sau cac file; dich la o tu xa thi ve `FILESYSTEM_DISK`.
//! - Dich la Default_Disk thi luu `disk_id = NULL` (quy uoc cua `file_disk`).
use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::time::Timestamp;
use serde_json::json;

use crate::jobs::DiskMigrationJob;
use crate::models::{DiskMigration, File, StorageDisk};
use crate::services::activity_log::{ActivityLogService, SUBJECT_TYPE_FILE};
use crate::services::file_versions::{FileVersionService, hash_content};
use crate::services::quota::parse_size;
use crate::services::thumbnails::ThumbnailService;
use crate::services::{disk_usage, file_disk, media_disks, messages};

pub const ACTION_MIGRATION_FAILED: &str = "disk_migration_failed";

const STATUS_QUEUED: &str = "queued";
const STATUS_RUNNING: &str = "running";
const STATUS_CANCELLED: &str = "cancelled";
const STATUS_COMPLETED: &str = "completed";
const STATUS_FAILED: &str = "failed";
const READ_LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum MigrateError {
    #[error("{}", messages::disk_not_found())]
    NotFound,
    #[error("{}", messages::migration_same_disk())]
    SameDisk,
    #[error("{}", messages::migration_insufficient_space(*free, *required))]
    InsufficientSpace { free: u64, required: u64 },
    #[error("{}", messages::migration_already_active())]
    AlreadyActive,
    #[error("{0}")]
    Other(laravel::Error),
}

impl MigrateError {
    pub fn status(&self) -> u16 {
        match self {
            Self::NotFound => 404,
            Self::SameDisk => 400,
            Self::InsufficientSpace { .. } => 507,
            Self::AlreadyActive => 409,
            Self::Other(err) => err.status().as_u16(),
        }
    }
}

impl From<laravel::Error> for MigrateError {
    fn from(err: laravel::Error) -> Self {
        Self::Other(err)
    }
}

/// Disk dich du cho `needed` byte? `free = None` (khong biet) thi cho qua (Req 5.9).
pub fn check_target_space(free: Option<u64>, needed: u64) -> Result<(), MigrateError> {
    match free {
        Some(free) if needed > free => Err(MigrateError::InsufficientSpace { free, required: needed }),
        _ => Ok(()),
    }
}

/// Ket qua xu ly mot file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOutcome {
    Moved { bytes: u64 },
    Failed { reason: String },
}

pub struct DiskMigrationService;

impl DiskMigrationService {
    /// Tao job `queued` va dua vao hang doi (Req 5.1, 5.9, 5.10, 5.11).
    pub async fn create(source_id: u64, target_id: u64) -> Result<DiskMigration, MigrateError> {
        if source_id == target_id {
            return Err(MigrateError::SameDisk);
        }
        let source = StorageDisk::find(source_id).await?.ok_or(MigrateError::NotFound)?;
        let target = StorageDisk::find(target_id).await?.ok_or(MigrateError::NotFound)?;

        let active = db::query!(
            "SELECT COUNT(*) FROM disk_migrations \
             WHERE source_disk_id = {source_id} AND status IN ('queued', 'running')"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        if active > 0 {
            return Err(MigrateError::AlreadyActive);
        }

        let required = pending_bytes(&source).await?;
        check_target_space(disk_usage::usage(&target).await?.free, required)?;

        let migration = create!(DiskMigration {
            source_disk_id: source_id,
            target_disk_id: target_id,
            status: STATUS_QUEUED.to_string(),
            total_files: 0,
            moved_files: 0,
            failed_files: 0,
            bytes_moved: 0,
            started_at: None,
            finished_at: None,
        })
        .await?;
        DiskMigrationJob::dispatch(DiskMigrationJob {
            migration_id: migration.id,
        })
        .await?;
        Ok(migration)
    }

    /// Dung job sau file dang xu ly (Req 5.7). Job `queued` ket thuc ngay.
    pub async fn cancel(migration_id: u64) -> laravel::Result<()> {
        let now: Timestamp = laravel::now().into();
        db::query!(
            "UPDATE disk_migrations SET status = {STATUS_CANCELLED}, finished_at = {now}, updated_at = {now} \
             WHERE id = {migration_id} AND status = {STATUS_QUEUED}"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE disk_migrations SET status = {STATUS_CANCELLED}, updated_at = {now} \
             WHERE id = {migration_id} AND status = {STATUS_RUNNING}"
        )
        .update()
        .await?;
        Ok(())
    }

    /// Chay (hoac chay lai) mot migration cho toi khi het file hoac bi huy.
    pub async fn run(migration_id: u64) -> laravel::Result<()> {
        let Some(migration) = DiskMigration::find(migration_id).await? else {
            return Ok(());
        };
        if migration.status != STATUS_QUEUED && migration.status != STATUS_RUNNING {
            return Ok(());
        }
        let source = StorageDisk::find(migration.source_disk_id)
            .await?
            .ok_or_else(|| laravel::Error::msg(messages::disk_not_found()))?;
        let target = StorageDisk::find(migration.target_disk_id)
            .await?
            .ok_or_else(|| laravel::Error::msg(messages::disk_not_found()))?;

        let ids = pending_file_ids(&source).await?;
        let now: Timestamp = laravel::now().into();
        let total = migration.moved_files + i64::try_from(ids.len()).unwrap_or(i64::MAX);
        let started_at = migration.started_at.unwrap_or(now);
        db::query!(
            "UPDATE disk_migrations SET status = {STATUS_RUNNING}, total_files = {total}, failed_files = 0, \
             started_at = {started_at}, finished_at = NULL, updated_at = {now} \
             WHERE id = {migration_id} AND status IN ('queued', 'running')"
        )
        .update()
        .await?;

        let mut moved = migration.moved_files;
        let mut failed = 0_i64;
        let mut bytes_moved = migration.bytes_moved;
        for id in ids {
            if current_status(migration_id).await? != STATUS_RUNNING {
                break;
            }
            let Some(file) = File::find(id).await? else {
                continue;
            };
            match Self::migrate_one(&target, &file).await? {
                StepOutcome::Moved { bytes } => {
                    moved += 1;
                    bytes_moved += i64::try_from(bytes).unwrap_or(i64::MAX);
                }
                StepOutcome::Failed { reason } => {
                    failed += 1;
                    ActivityLogService::record_subject(
                        None,
                        ACTION_MIGRATION_FAILED,
                        SUBJECT_TYPE_FILE,
                        file.id,
                        Some(json!({
                            "migration_id": migration_id,
                            "source_disk_id": source.id,
                            "target_disk_id": target.id,
                            "reason": reason,
                        })),
                    )
                    .await;
                }
            }
            let now: Timestamp = laravel::now().into();
            db::table("disk_migrations")
                .filter(col("id").eq(migration_id))
                .update(values! { moved_files: moved, failed_files: failed, bytes_moved: bytes_moved, updated_at: now })
                .await?;
        }

        let failed_thumbnails = Self::move_thumbnails(migration_id, &source, &target).await?;
        if failed_thumbnails > 0 {
            failed += failed_thumbnails;
            db::table("disk_migrations")
                .filter(col("id").eq(migration_id))
                .update(values! { failed_files: failed })
                .await?;
        }

        let final_status = if failed > 0 { STATUS_FAILED } else { STATUS_COMPLETED };
        let now: Timestamp = laravel::now().into();
        db::query!(
            "UPDATE disk_migrations SET status = {final_status}, finished_at = {now}, updated_at = {now} \
             WHERE id = {migration_id} AND status = {STATUS_RUNNING}"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE disk_migrations SET finished_at = {now} \
             WHERE id = {migration_id} AND status = {STATUS_CANCELLED} AND finished_at IS NULL"
        )
        .update()
        .await?;
        disk_usage::invalidate(source.id);
        disk_usage::invalidate(target.id);
        Ok(())
    }

    /// Chuyen thumbnail dang nam tren nguon, tra ve so ban loi (giu nguyen o nguon).
    async fn move_thumbnails(migration_id: u64, source: &StorageDisk, target: &StorageDisk) -> laravel::Result<i64> {
        let disk = media_disks::name_for(target);
        let mut failed = 0_i64;
        for media_id in media_disks::media_on(source).await? {
            if current_status(migration_id).await? != STATUS_RUNNING {
                break;
            }
            if let Err(err) = Box::pin(ThumbnailService::move_to(media_id, &disk)).await {
                failed += 1;
                tracing::warn!(migration_id, media_id, error = %err, "could not move thumbnail");
            }
        }
        Ok(failed)
    }

    /// Copy file va moi phien ban -> so hash tung object -> doi `disk_id` ->
    /// xoa nguon (Req 5.3, 5.4). Mot object loi thi xoa het ban da copy sang
    /// dich va giu nguon. Loi cua rieng file nay thanh `Failed`; chi loi DB
    /// sau cung moi tra `Err`.
    async fn migrate_one(target: &StorageDisk, file: &File) -> laravel::Result<StepOutcome> {
        let fail = |reason: String| Ok(StepOutcome::Failed { reason });
        let Some(path) = file.path.clone() else {
            return fail("file has no stored path".to_string());
        };
        if file.file_type == "link" {
            return fail("a link has no stored content".to_string());
        }

        let file_id = file.id;
        let target_id = target.id;
        let default_flag = i64::from(target.is_default);
        let clash = db::query!(
            "SELECT COUNT(*) FROM files WHERE path = {path} AND id <> {file_id} \
             AND (disk_id = {target_id} OR ({default_flag} = 1 AND disk_id IS NULL))"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        if clash > 0 {
            return fail("another file already uses this path on the target disk".to_string());
        }

        // Default_Disk luu `disk_id = NULL` (quy uoc cua `file_disk`).
        let new_disk_id = (!target.is_default).then_some(target.id);
        if let Err(err) = file_disk::ensure_can_store(target, 0).await {
            return fail(format!("cannot open target disk: {err}"));
        }
        let versions = FileVersionService::list(file.id).await?;
        let mut paths = vec![path];
        // Phien ban dang chunk nam trong `blobs` (disk rieng), khong di theo file.
        paths.extend(versions.into_iter().filter_map(|v| v.storage_path));

        let mut created: Vec<String> = Vec::new();
        let mut bytes = 0_u64;
        for object in &paths {
            match Self::copy_verified(file.disk_id, new_disk_id, object, &mut created).await {
                Ok(len) => bytes += len,
                Err(reason) => {
                    Self::remove_copies(new_disk_id, &created).await;
                    return fail(reason);
                }
            }
        }

        let update = db::query!("UPDATE files SET disk_id = {new_disk_id} WHERE id = {file_id}")
            .update()
            .await;
        if let Err(err) = update {
            Self::remove_copies(new_disk_id, &created).await;
            return Err(err);
        }
        // A read-only source keeps its originals.
        if file_disk::is_read_only(file.disk_id).await? {
            return Ok(StepOutcome::Moved { bytes });
        }
        for object in &paths {
            if let Err(err) = file_disk::delete(file.disk_id, object).await {
                tracing::warn!(file_id, path = object.as_str(), error = %err, "migrated but could not delete source copy");
            }
        }
        Ok(StepOutcome::Moved { bytes })
    }

    /// Copy mot object, doc lai ban dich va so SHA-256. Ban moi tao duoc ghi vao
    /// `created`; object da co o dich chi chap nhan neu giong het (khong ghi de).
    async fn copy_verified(
        source: Option<u64>,
        target: Option<u64>,
        path: &str,
        created: &mut Vec<String>,
    ) -> Result<u64, String> {
        let content = file_disk::get(source, path)
            .await
            .map_err(|err| format!("cannot read source {path}: {err}"))?;
        let hash = hash_content(&content);
        let len = content.len() as u64;
        let target_disk = file_disk::disk_for(target)
            .await
            .map_err(|err| format!("cannot open target disk: {err}"))?;
        let preexisting = target_disk
            .exists(path)
            .await
            .map_err(|err| format!("cannot check target: {err}"))?;
        if preexisting {
            return match target_disk.get_with_limit(path, READ_LIMIT).await {
                Ok(existing) if hash_content(&existing) == hash => Ok(len),
                Ok(_) => Err(format!(
                    "a different object already exists at {path} on the target disk"
                )),
                Err(err) => Err(format!("cannot read existing target object {path}: {err}")),
            };
        }
        created.push(path.to_string());
        target_disk
            .put(path, content.clone())
            .await
            .map_err(|err| format!("cannot write target {path}: {err}"))?;
        match target_disk.get_with_limit(path, READ_LIMIT).await {
            Ok(copied) if hash_content(&copied) == hash => Ok(len),
            Ok(_) => Err(format!("content hash mismatch between source and target for {path}")),
            Err(err) => Err(format!("cannot read back target copy {path}: {err}")),
        }
    }

    async fn remove_copies(target: Option<u64>, created: &[String]) {
        for path in created {
            if let Err(err) = file_disk::delete(target, path).await {
                tracing::warn!(path = path.as_str(), error = %err, "could not remove target copy");
            }
        }
    }
}
async fn current_status(migration_id: u64) -> laravel::Result<String> {
    Ok(DiskMigration::find(migration_id)
        .await?
        .map(|m| m.status)
        .unwrap_or_else(|| STATUS_CANCELLED.to_string()))
}

/// File con o nguon va co noi dung luu tru (khong tinh `link`). Disk mac dinh
/// gom ca `disk_id IS NULL`.
async fn pending_rows(source: &StorageDisk) -> laravel::Result<Vec<(u64, String)>> {
    let source_id = source.id;
    let default_flag = i64::from(source.is_default);
    let rows = db::query!(
        "SELECT id, size FROM files WHERE path IS NOT NULL AND type <> 'link' \
         AND (disk_id = {source_id} OR ({default_flag} = 1 AND disk_id IS NULL)) ORDER BY id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get::<u64>("id")?, row.try_get::<String>("size")?)))
        .collect()
}

async fn pending_file_ids(source: &StorageDisk) -> laravel::Result<Vec<u64>> {
    Ok(pending_rows(source).await?.into_iter().map(|(id, _)| id).collect())
}

async fn pending_bytes(source: &StorageDisk) -> laravel::Result<u64> {
    let mut total = pending_rows(source).await?.iter().fold(0_u64, |sum, (id, size)| {
        sum.saturating_add(u64::try_from(parse_size(*id, size)).unwrap_or(0))
    });
    let source_id = source.id;
    let default_flag = i64::from(source.is_default);
    let rows = db::query!(
        "SELECT v.file_id, v.size FROM file_versions v JOIN files f ON f.id = v.file_id \
         WHERE f.path IS NOT NULL AND f.type <> 'link' \
         AND (f.disk_id = {source_id} OR ({default_flag} = 1 AND f.disk_id IS NULL))"
    )
    .select()
    .await?;
    for row in &rows {
        let size = parse_size(row.try_get::<u64>("file_id")?, &row.try_get::<String>("size")?);
        total = total.saturating_add(u64::try_from(size).unwrap_or(0));
    }
    Ok(total)
}
