//! Trash_Purger (Req 9.5, 9.7, 9.9): xoa vinh vien moi file/folder da xoa mem
//! co `deleted_at` cu hon `TRASH_RETENTION_DAYS` ngay, kem noi dung luu tru va
//! File_Version. Khong co dieu kien phu (khong phu thuoc quota hay quyen).
//!
//! - Logic xoa vinh vien dung lai nhu handler `delete_permanently`:
//!   `QuotaService::release_*` + `FileVersionService::detach_all` trong cung
//!   transaction, object xoa sau commit.
//! - Loi cua mot item chi duoc ghi log (id + loi) va vong lap di tiep (Req 9.7).
//! - Dong ho tiem duoc (`Clock`) de test khong phu thuoc gio he thong.
use std::future::Future;

use laravel::db;
use laravel::time::{Timestamp, ToSpan};

use crate::models::{File, Folder};
use crate::services::file_versions::FileVersionService;
use crate::services::quota::QuotaService;
use crate::services::storage as storage_service;
use crate::services::thumbnails::ThumbnailService;

/// So ngay giu item trong thung rac truoc khi xoa vinh vien (Req 9.5). Dung
/// chung voi phep tinh "so ngay con lai" cua danh sach thung rac (Req 9.6).
pub const TRASH_RETENTION_DAYS: i64 = 30;

/// Nguon thoi gian cho purger.
pub trait Clock: Sync {
    fn now(&self) -> Timestamp;
}

/// Dong ho he thong.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        laravel::now().into()
    }
}

/// Moc cat: item co `deleted_at` < moc nay thi bi xoa vinh vien.
pub fn purge_cutoff(now: Timestamp) -> laravel::Result<Timestamp> {
    let window = (TRASH_RETENTION_DAYS * 24).hours();
    now.checked_sub(window)
        .map_err(|err| laravel::Error::msg(format!("cannot compute trash purge cutoff: {err}")))
}

/// Quyet dinh thuan tuy: item xoa mem tai `deleted_at` co qua han tai `now`
/// khong (cu hon 30 ngay, nghia la nghiem ngat truoc moc 30 ngay).
pub fn is_expired(deleted_at: Timestamp, now: Timestamp) -> bool {
    purge_cutoff(now).map(|cutoff| deleted_at < cutoff).unwrap_or(false)
}

/// Ket qua mot lan chay.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PurgeReport {
    pub purged_files: Vec<i64>,
    pub purged_folders: Vec<i64>,
    pub failed_files: Vec<i64>,
    pub failed_folders: Vec<i64>,
}

/// Chay `purge` cho tung id; loi cua mot id duoc ghi log va bo qua (Req 9.7).
/// Tra `(thanh cong, that bai)`.
pub async fn purge_each<F, Fut>(kind: &str, ids: &[i64], mut purge: F) -> (Vec<i64>, Vec<i64>)
where
    F: FnMut(i64) -> Fut,
    Fut: Future<Output = laravel::Result<()>>,
{
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    for &id in ids {
        match purge(id).await {
            Ok(()) => ok.push(id),
            Err(err) => {
                tracing::error!(item_id = id, kind, error = %err, "trash purge failed for item {id}");
                failed.push(id);
            }
        }
    }
    (ok, failed)
}

pub struct TrashPurger;

impl TrashPurger {
    /// Xoa vinh vien moi item het han tai thoi diem cua `clock`.
    pub async fn run(clock: &dyn Clock) -> laravel::Result<PurgeReport> {
        let cutoff = purge_cutoff(clock.now())?;

        let file_ids = Self::expired_file_ids(cutoff).await?;
        let (purged_files, failed_files) = purge_each("file", &file_ids, Self::purge_file).await;

        // File truoc, folder sau: folder het han keo theo ca cay (nhu
        // `delete_permanently`), nen folder da bi go cung cay truoc do duoc bo qua.
        let folder_ids = Self::expired_folder_ids(cutoff).await?;
        let (purged_folders, failed_folders) = purge_each("folder", &folder_ids, Self::purge_folder).await;

        tracing::info!(
            files = purged_files.len(),
            folders = purged_folders.len(),
            failed = failed_files.len() + failed_folders.len(),
            "trash purge finished"
        );
        Ok(PurgeReport {
            purged_files,
            purged_folders,
            failed_files,
            failed_folders,
        })
    }

    async fn expired_file_ids(cutoff: Timestamp) -> laravel::Result<Vec<i64>> {
        let files = File::query()
            .filter(File::deleted_at.is_not_null() & File::deleted_at.lt(cutoff))
            .order_by(File::id)
            .get()
            .await?;
        Ok(files.into_iter().map(|f| f.id).collect())
    }

    async fn expired_folder_ids(cutoff: Timestamp) -> laravel::Result<Vec<i64>> {
        let folders = Folder::query()
            .filter(Folder::deleted_at.is_not_null() & Folder::deleted_at.lt(cutoff))
            .order_by(Folder::id)
            .get()
            .await?;
        Ok(folders.into_iter().map(|f| f.id).collect())
    }

    /// Xoa vinh vien mot file (khop `files::delete_permanently`).
    async fn purge_file(id: i64) -> laravel::Result<()> {
        let Some(file) = File::find_with_trashed(id).await? else {
            return Ok(());
        };
        let path = file.path.clone();
        let file_type = file.file_type.clone();
        let version_paths = db::transaction(async |_tx| {
            QuotaService::release_file(&file).await?;
            let paths = FileVersionService::detach_all(file.id).await?;
            file.force_delete().await?;
            Ok(paths)
        })
        .await?;
        FileVersionService::delete_objects(&version_paths).await;
        ThumbnailService::delete(file.id).await;
        if file_type != "link"
            && let Some(path) = path
        {
            storage_service::delete_object(&path).await?;
        }
        Ok(())
    }

    /// Xoa vinh vien mot folder cung ca cay (khop `folders::delete_permanently`).
    async fn purge_folder(id: i64) -> laravel::Result<()> {
        let Some(folder) = Folder::find_with_trashed(id).await? else {
            return Ok(());
        };
        folder.delete_files_in_storage().await?;
        let (version_paths, file_ids) = db::transaction(async |_tx| {
            QuotaService::release_folder_tree(folder.id).await?;
            let mut paths = Vec::new();
            let mut file_ids = Vec::new();
            let mut stack = vec![folder.id];
            while let Some(folder_id) = stack.pop() {
                for file in File::all_in_folder(folder_id).await? {
                    paths.extend(FileVersionService::detach_all(file.id).await?);
                    file_ids.push(file.id);
                }
                for child in Folder::children_with_trashed(folder_id).await? {
                    stack.push(child.id);
                }
            }
            folder.force_delete().await?;
            Ok((paths, file_ids))
        })
        .await?;
        FileVersionService::delete_objects(&version_paths).await;
        ThumbnailService::delete_many(&file_ids).await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedClock(Timestamp);
    impl Clock for FixedClock {
        fn now(&self) -> Timestamp {
            self.0
        }
    }

    fn ts(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).unwrap()
    }

    const DAY: i64 = 86_400;

    #[test]
    fn expiry_is_strictly_older_than_thirty_days() {
        let now = ts(100 * DAY);
        let clock = FixedClock(now);
        assert!(is_expired(ts(100 * DAY - 30 * DAY - 1), clock.now()));
        assert!(!is_expired(ts(100 * DAY - 30 * DAY), clock.now()));
        assert!(!is_expired(ts(100 * DAY - 29 * DAY), clock.now()));
        assert!(!is_expired(ts(100 * DAY), clock.now()));
    }

    #[tokio::test]
    async fn one_failure_does_not_stop_the_batch() {
        let (ok, failed) = purge_each("file", &[1, 2, 3], |id| async move {
            if id == 2 {
                Err(laravel::Error::msg("boom"))
            } else {
                Ok(())
            }
        })
        .await;
        assert_eq!(ok, vec![1, 3]);
        assert_eq!(failed, vec![2]);
    }
}
