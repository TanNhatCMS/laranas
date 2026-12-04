//! Quota theo user (Req 8). Bang `user_quotas` (`user_id` PK, `quota_bytes`,
//! `used_bytes`).
//!
//! Quy uoc cap nhat `used_bytes`: `adjust` / `release_*` phai duoc goi
//! TRUOC khi thay doi bang `files` / `file_versions` va ben trong CUNG
//! `db::transaction` voi thay doi do (Req 8.4). Ly do: neu hang quota chua
//! ton tai, `ensure_row` tinh `used_bytes` ban dau tu du lieu hien co; goi
//! sau khi da sua du lieu se dem trung thay doi.
use std::collections::HashMap;

use laravel::db;

use crate::models::{File, Folder};

/// 15 GiB (khop default cua cot `user_quotas.quota_bytes`).
pub const DEFAULT_QUOTA_BYTES: i64 = 16_106_127_360;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub used_bytes: i64,
    pub quota_bytes: i64,
    pub file_count: i64,
}

/// Upload se vuot quota; mang so lieu hien tai de tra ve client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaExceeded {
    pub used_bytes: i64,
    pub quota_bytes: i64,
}

/// Parse `files.size` / `file_versions.size` (chuoi). Gia tri khong phai so
/// nguyen khong am (rong, chu, am, tran i64, co dau/khoang trang) -> 0 va ghi
/// warning co `id` cua file (Req 8.7).
pub fn parse_size(file_id: i64, raw: &str) -> i64 {
    if !raw.is_empty()
        && raw.bytes().all(|b| b.is_ascii_digit())
        && let Ok(value) = raw.parse::<i64>()
    {
        return value;
    }
    tracing::warn!(
        file_id,
        size = raw,
        "files.size is not a non-negative integer; counted as 0 (file id {file_id})"
    );
    0
}

/// Quyet dinh thuan tuy: upload `incoming` byte co vuot quota khong.
pub fn would_exceed(used_bytes: i64, quota_bytes: i64, incoming: i64) -> bool {
    used_bytes.saturating_add(incoming.max(0)) > quota_bytes
}

pub struct QuotaService;

impl QuotaService {
    /// Tong byte hien tai cua user: file (ke ca file trong thung rac, chua xoa
    /// vinh vien) + File_Version cua cac file do (Req 8.2, 8.6).
    pub async fn compute_used(user_id: i64) -> laravel::Result<i64> {
        let mut total: i64 = 0;
        let files = db::query!("SELECT id, size FROM files WHERE user_id = {user_id}")
            .select()
            .await?;
        for row in files {
            let id: i64 = row.try_get("id")?;
            let size: String = row.try_get("size")?;
            total = total.saturating_add(parse_size(id, &size));
        }
        let versions = db::query!(
            "SELECT v.size AS size, f.id AS file_id FROM file_versions v \
             JOIN files f ON f.id = v.file_id WHERE f.user_id = {user_id}"
        )
        .select()
        .await?;
        for row in versions {
            let file_id: i64 = row.try_get("file_id")?;
            let size: String = row.try_get("size")?;
            total = total.saturating_add(parse_size(file_id, &size));
        }
        Ok(total)
    }

    /// Tao hang quota (quota mac dinh, `used_bytes` tinh tu du lieu co san)
    /// neu chua co.
    pub async fn ensure_row(user_id: i64) -> laravel::Result<()> {
        let exists = db::query!("SELECT COUNT(*) FROM user_quotas WHERE user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        if exists > 0 {
            return Ok(());
        }
        let used = Self::compute_used(user_id).await?;
        let quota = DEFAULT_QUOTA_BYTES;
        db::query!(
            "INSERT INTO user_quotas (user_id, quota_bytes, used_bytes, updated_at) \
             VALUES ({user_id}, {quota}, {used}, CURRENT_TIMESTAMP) ON CONFLICT (user_id) DO NOTHING"
        )
        .insert()
        .await?;
        Ok(())
    }

    /// Doc usage (Req 8.2): used / quota / so file cua user.
    pub async fn usage(user_id: i64) -> laravel::Result<Usage> {
        Self::ensure_row(user_id).await?;
        let row = db::query!("SELECT quota_bytes, used_bytes FROM user_quotas WHERE user_id = {user_id}")
            .select_one()
            .await?;
        let (quota_bytes, used_bytes) = match row {
            Some(row) => (row.try_get::<i64>("quota_bytes")?, row.try_get::<i64>("used_bytes")?),
            None => (DEFAULT_QUOTA_BYTES, 0),
        };
        let file_count = db::query!("SELECT COUNT(*) FROM files WHERE user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        Ok(Usage {
            used_bytes,
            quota_bytes,
            file_count,
        })
    }

    /// Kiem tra truoc khi ghi noi dung (Req 8.3). `Some` -> handler tra 413.
    pub async fn check_upload(user_id: i64, incoming_bytes: i64) -> laravel::Result<Option<QuotaExceeded>> {
        let usage = Self::usage(user_id).await?;
        Ok(
            would_exceed(usage.used_bytes, usage.quota_bytes, incoming_bytes).then_some(QuotaExceeded {
                used_bytes: usage.used_bytes,
                quota_bytes: usage.quota_bytes,
            }),
        )
    }

    /// Cong/tru `used_bytes` (khong xuong duoi 0) trong transaction (long
    /// vao transaction ngoai bang savepoint neu co). Xem quy uoc o dau file.
    pub async fn adjust(user_id: i64, delta: i64) -> laravel::Result<()> {
        db::transaction(async |_tx| {
            Self::ensure_row(user_id).await?;
            db::query!(
                "UPDATE user_quotas SET \
                 used_bytes = CASE WHEN used_bytes + {delta} < 0 THEN 0 ELSE used_bytes + {delta} END, \
                 updated_at = CURRENT_TIMESTAMP WHERE user_id = {user_id}"
            )
            .update()
            .await?;
            Ok(())
        })
        .await
    }

    /// Byte cua mot file: `files.size` + moi File_Version cua no.
    async fn file_total(file: &File) -> laravel::Result<i64> {
        let mut total = parse_size(file.id, &file.size);
        let file_id = file.id;
        let versions = db::query!("SELECT size FROM file_versions WHERE file_id = {file_id}")
            .select()
            .await?;
        for row in versions {
            let size: String = row.try_get("size")?;
            total = total.saturating_add(parse_size(file.id, &size));
        }
        Ok(total)
    }

    /// Giai phong quota cua chu file TRUOC KHI xoa vinh vien file do (Req 8.4).
    pub async fn release_file(file: &File) -> laravel::Result<()> {
        let total = Self::file_total(file).await?;
        Self::adjust(file.user_id, -total).await
    }

    /// Giai phong quota cho moi file (ke ca trong thung rac) trong cay folder,
    /// theo tung chu file. Goi TRUOC khi xoa vinh vien folder.
    pub async fn release_folder_tree(folder_id: i64) -> laravel::Result<()> {
        let mut per_user: HashMap<i64, i64> = HashMap::new();
        let mut stack = vec![folder_id];
        while let Some(current) = stack.pop() {
            for file in File::all_in_folder(current).await? {
                let total = Self::file_total(&file).await?;
                let entry = per_user.entry(file.user_id).or_insert(0);
                *entry = entry.saturating_add(total);
            }
            for child in Folder::children_with_trashed(current).await? {
                stack.push(child.id);
            }
        }
        db::transaction(async |_tx| {
            for (user_id, total) in &per_user {
                Self::adjust(*user_id, -*total).await?;
            }
            Ok(())
        })
        .await
    }

    /// Admin doi quota (Req 8.1).
    pub async fn set_quota(user_id: i64, quota_bytes: i64) -> laravel::Result<()> {
        db::transaction(async |_tx| {
            Self::ensure_row(user_id).await?;
            db::query!(
                "UPDATE user_quotas SET quota_bytes = {quota_bytes}, updated_at = CURRENT_TIMESTAMP \
                 WHERE user_id = {user_id}"
            )
            .update()
            .await?;
            Ok(())
        })
        .await
    }

    /// Admin tinh lai `used_bytes` tu kich thuoc luu tru (Req 8.5). `None` =
    /// moi user. Tra `(user_id, used_bytes)` tung user.
    pub async fn recalculate(user_id: Option<i64>) -> laravel::Result<Vec<(i64, i64)>> {
        db::transaction(async |_tx| {
            let ids: Vec<i64> = match user_id {
                Some(id) => vec![id],
                None => {
                    let rows = db::query!("SELECT id FROM users ORDER BY id").select().await?;
                    let mut ids = Vec::with_capacity(rows.len());
                    for row in rows {
                        ids.push(row.try_get::<i64>("id")?);
                    }
                    ids
                }
            };
            let default_quota = DEFAULT_QUOTA_BYTES;
            let mut out = Vec::with_capacity(ids.len());
            for id in ids {
                let used = Self::compute_used(id).await?;
                db::query!(
                    "INSERT INTO user_quotas (user_id, quota_bytes, used_bytes, updated_at) \
                     VALUES ({id}, {default_quota}, {used}, CURRENT_TIMESTAMP) \
                     ON CONFLICT (user_id) DO UPDATE SET used_bytes = excluded.used_bytes, \
                     updated_at = CURRENT_TIMESTAMP"
                )
                .insert()
                .await?;
                out.push((id, used));
            }
            Ok(out)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_size_accepts_digits_only() {
        assert_eq!(parse_size(1, "0"), 0);
        assert_eq!(parse_size(1, "12345"), 12345);
        for bad in ["", "abc", "-5", "1.5", " 7", "+7", "99999999999999999999"] {
            assert_eq!(parse_size(1, bad), 0, "{bad:?}");
        }
    }

    #[test]
    fn would_exceed_boundaries() {
        assert!(!would_exceed(90, 100, 10));
        assert!(would_exceed(90, 100, 11));
    }
}
