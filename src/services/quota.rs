//! Quota theo user (Req 8). Bang `user_quotas` (`user_id` PK, `quota_bytes`,
//! `used_bytes`).
//!
//! Quy uoc cap nhat `used_bytes`: `adjust` / `release_*` phai duoc goi
//! TRUOC khi thay doi bang `files` / `file_versions` va ben trong CUNG
//! `db::transaction` voi thay doi do (Req 8.4). Ly do: neu hang quota chua
//! ton tai, `ensure_row` tinh `used_bytes` ban dau tu du lieu hien co; goi
//! sau khi da sua du lieu se dem trung thay doi.
use std::collections::{BTreeMap, HashMap};

use laravel::db::{self, col};

use crate::models::File;

/// 15 GiB (khop default cua cot `user_quotas.quota_bytes`).
pub const DEFAULT_QUOTA_BYTES: i64 = 16_106_127_360;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub used_bytes: i64,
    pub quota_bytes: i64,
    pub file_count: i64,
}

/// Tai khoan bi tinh quota: user, hoac shared drive neu noi dung nam trong
/// cay folder cua drive (Req 14.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuotaAccount {
    User(u64),
    Drive(u64),
}

/// Upload se vuot quota; mang so lieu hien tai de tra ve client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaExceeded {
    pub used_bytes: i64,
    pub quota_bytes: i64,
}

/// Vi sao mot lan chuyen file/folder bi tu choi; chua ghi gi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveRefused {
    /// Shared drive nhan khong du cho.
    DriveFull(QuotaExceeded),
    /// Noi dung ra khoi drive nhung mot nguoi tai len khong du cho. Khong mang so lieu: nguoi
    /// chuyen thuong khong phai nguoi do.
    UploaderFull,
}

/// Parse kich thuoc client gui dang chuoi (upload link). Gia tri khong phai so
/// nguyen khong am (rong, chu, am, tran i64, co dau/khoang trang) -> 0 va ghi
/// warning co `id` cua file (Req 8.7).
pub fn parse_size(file_id: u64, raw: &str) -> i64 {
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
    /// vinh vien) + File_Version cua cac file do (Req 8.2, 8.6). File nam
    /// trong cay folder cua mot shared drive KHONG tinh cho user ma tinh cho
    /// drive (Req 14.3).
    pub async fn compute_used(user_id: u64) -> laravel::Result<i64> {
        Ok(db::query!(
            "WITH RECURSIVE drive(id) AS ( \
               SELECT root_folder_id FROM shared_drives \
               UNION SELECT c.id FROM folders c JOIN drive ON c.folder_id = drive.id) \
             SELECT CAST(COALESCE(SUM(f.size + COALESCE( \
               (SELECT SUM(v.size) FROM file_versions v WHERE v.file_id = f.id), 0)), 0) AS BIGINT) \
             FROM files f WHERE f.user_id = {user_id} AND f.folder_id NOT IN (SELECT id FROM drive)"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0))
    }

    /// Tat ca folder (ke ca da xoa mem) nam trong cay cua `root_id`, gom ca root.
    pub async fn tree_folder_ids(root_id: u64) -> laravel::Result<Vec<u64>> {
        // UNION (khong phai UNION ALL) dung lai ca khi du lieu cha-con bi vong.
        db::query!(
            "WITH RECURSIVE tree(id) AS ( \
               SELECT CAST({root_id} AS BIGINT) \
               UNION SELECT c.id FROM folders c JOIN tree ON c.folder_id = tree.id) \
             SELECT id FROM tree"
        )
        .select()
        .await?
        .iter()
        .map(|row| row.try_get::<u64>("id"))
        .collect()
    }

    /// Shared drive chua `folder_id` (di nguoc len cha toi `root_folder_id`).
    pub async fn drive_for_folder(folder_id: u64) -> laravel::Result<Option<u64>> {
        // Gioi han do sau de khong lap vo han neu du lieu cha-con bi vong.
        db::query!(
            "WITH RECURSIVE up(id, parent_id, depth) AS ( \
               SELECT id, folder_id, 0 FROM folders WHERE id = {folder_id} \
               UNION ALL SELECT p.id, p.folder_id, up.depth + 1 FROM folders p \
                 JOIN up ON p.id = up.parent_id WHERE up.depth < 1024) \
             SELECT d.id FROM up JOIN shared_drives d ON d.root_folder_id = up.id \
             ORDER BY up.depth, d.id LIMIT 1"
        )
        .scalar::<u64>()
        .await
    }

    /// Tai khoan quota cho noi dung dat trong `folder_id` do `user_id` tai len:
    /// drive neu folder thuoc shared drive, nguoc lai la user (Req 14.3).
    pub async fn account_for(user_id: u64, folder_id: u64) -> laravel::Result<QuotaAccount> {
        Ok(match Self::drive_for_folder(folder_id).await? {
            Some(drive_id) => QuotaAccount::Drive(drive_id),
            None => QuotaAccount::User(user_id),
        })
    }

    /// Tong byte hien tai cua shared drive (file + File_Version trong cay).
    pub async fn compute_drive_used(drive_id: u64) -> laravel::Result<i64> {
        Ok(Self::drive_totals(drive_id).await?.0)
    }

    /// `(tong byte ke ca File_Version, so file)` trong cay cua drive, ke ca thung rac.
    async fn drive_totals(drive_id: u64) -> laravel::Result<(i64, i64)> {
        let row = db::query!(
            "WITH RECURSIVE tree(id) AS ( \
               SELECT root_folder_id FROM shared_drives WHERE id = {drive_id} \
               UNION SELECT c.id FROM folders c JOIN tree ON c.folder_id = tree.id) \
             SELECT CAST(COALESCE(SUM(f.size + COALESCE( \
               (SELECT SUM(v.size) FROM file_versions v WHERE v.file_id = f.id), 0)), 0) AS BIGINT) AS bytes, \
               COUNT(*) AS n \
             FROM files f JOIN tree ON tree.id = f.folder_id"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::Error::msg("drive totals query returned no row"))?;
        Ok((row.try_get("bytes")?, row.try_get("n")?))
    }

    /// Tao hang quota cua drive (quota mac dinh, `used_bytes` tinh tu cay) neu chua co.
    pub async fn ensure_drive_row(drive_id: u64) -> laravel::Result<()> {
        let exists = db::query!("SELECT COUNT(*) FROM shared_drive_quotas WHERE shared_drive_id = {drive_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        if exists > 0 {
            return Ok(());
        }
        let used = Self::compute_drive_used(drive_id).await?;
        let quota = DEFAULT_QUOTA_BYTES;
        db::query!(
            "INSERT INTO shared_drive_quotas (shared_drive_id, quota_bytes, used_bytes, updated_at) \
             VALUES ({drive_id}, {quota}, {used}, CURRENT_TIMESTAMP) ON CONFLICT (shared_drive_id) DO NOTHING"
        )
        .insert()
        .await?;
        Ok(())
    }

    /// Usage cua shared drive (file_count = so file trong cay, ke ca thung rac).
    pub async fn drive_usage(drive_id: u64) -> laravel::Result<Usage> {
        Self::ensure_drive_row(drive_id).await?;
        let row =
            db::query!("SELECT quota_bytes, used_bytes FROM shared_drive_quotas WHERE shared_drive_id = {drive_id}")
                .select_one()
                .await?;
        let (quota_bytes, used_bytes) = match row {
            Some(row) => (row.try_get::<i64>("quota_bytes")?, row.try_get::<i64>("used_bytes")?),
            None => (DEFAULT_QUOTA_BYTES, 0),
        };
        let file_count = Self::drive_totals(drive_id).await?.1;
        Ok(Usage {
            used_bytes,
            quota_bytes,
            file_count,
        })
    }

    /// Admin doi quota cua drive.
    pub async fn set_drive_quota(drive_id: u64, quota_bytes: i64) -> laravel::Result<()> {
        db::transaction(async |_tx| {
            Self::ensure_drive_row(drive_id).await?;
            db::query!(
                "UPDATE shared_drive_quotas SET quota_bytes = {quota_bytes}, updated_at = CURRENT_TIMESTAMP \
                 WHERE shared_drive_id = {drive_id}"
            )
            .update()
            .await?;
            Ok(())
        })
        .await
    }

    /// Kiem tra truoc khi ghi noi dung vao `folder_id`: tinh vao drive neu
    /// folder thuoc drive, nguoc lai tinh vao `user_id` (Req 8.3, 14.3).
    pub async fn check_upload_in(
        user_id: u64,
        folder_id: u64,
        incoming_bytes: i64,
    ) -> laravel::Result<Option<QuotaExceeded>> {
        match Self::account_for(user_id, folder_id).await? {
            QuotaAccount::User(id) => Self::check_upload(id, incoming_bytes).await,
            QuotaAccount::Drive(id) => {
                let usage = Self::drive_usage(id).await?;
                Ok(
                    would_exceed(usage.used_bytes, usage.quota_bytes, incoming_bytes).then_some(QuotaExceeded {
                        used_bytes: usage.used_bytes,
                        quota_bytes: usage.quota_bytes,
                    }),
                )
            }
        }
    }

    /// Nhu `adjust` nhung theo tai khoan da xac dinh (user hoac drive).
    pub async fn adjust_account(account: QuotaAccount, delta: i64) -> laravel::Result<()> {
        match account {
            QuotaAccount::User(id) => Self::adjust(id, delta).await,
            QuotaAccount::Drive(drive_id) => {
                db::transaction(async |_tx| {
                    Self::ensure_drive_row(drive_id).await?;
                    db::query!(
                        "UPDATE shared_drive_quotas SET \
                         used_bytes = CASE WHEN used_bytes + {delta} < 0 THEN 0 ELSE used_bytes + {delta} END, \
                         updated_at = CURRENT_TIMESTAMP WHERE shared_drive_id = {drive_id}"
                    )
                    .update()
                    .await?;
                    Ok(())
                })
                .await
            }
        }
    }

    /// `adjust` theo folder dich cua noi dung (Req 14.3).
    pub async fn adjust_in(user_id: u64, folder_id: u64, delta: i64) -> laravel::Result<()> {
        let account = Self::account_for(user_id, folder_id).await?;
        Self::adjust_account(account, delta).await
    }
    /// Tao hang quota (quota mac dinh, `used_bytes` tinh tu du lieu co san)
    /// neu chua co.
    pub async fn ensure_row(user_id: u64) -> laravel::Result<()> {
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
    pub async fn usage(user_id: u64) -> laravel::Result<Usage> {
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
    pub async fn check_upload(user_id: u64, incoming_bytes: i64) -> laravel::Result<Option<QuotaExceeded>> {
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
    pub async fn adjust(user_id: u64, delta: i64) -> laravel::Result<()> {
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
        let file_id = file.id;
        let versions =
            db::query!("SELECT CAST(COALESCE(SUM(size), 0) AS BIGINT) FROM file_versions WHERE file_id = {file_id}")
                .scalar::<i64>()
                .await?
                .unwrap_or(0);
        Ok(file.size.saturating_add(versions))
    }

    /// Giai phong quota cua chu file TRUOC KHI xoa vinh vien file do (Req 8.4).
    pub async fn release_file(file: &File) -> laravel::Result<()> {
        let total = Self::file_total(file).await?;
        Self::adjust_in(file.user_id, file.folder_id, -total).await
    }

    /// Doi chu file va chuyen dung luong (noi dung + phien ban) sang chu moi.
    pub async fn change_owner(file: &File, user_id: u64) -> laravel::Result<()> {
        let total = Self::file_total(file).await?;
        let file_id = file.id;
        db::transaction(async |_tx| {
            Self::adjust_in(file.user_id, file.folder_id, -total).await?;
            db::query!("UPDATE files SET user_id = {user_id} WHERE id = {file_id}")
                .update()
                .await?;
            Self::adjust_in(user_id, file.folder_id, total).await
        })
        .await
    }

    /// `(folder_id, user_id, byte)` cua moi file (ke ca trong thung rac, gom File_Version) trong
    /// cay folder, gop theo folder va chu file.
    async fn tree_bytes(folder_id: u64) -> laravel::Result<Vec<(u64, u64, i64)>> {
        db::query!(
            "WITH RECURSIVE tree(id) AS ( \
               SELECT CAST({folder_id} AS BIGINT) \
               UNION SELECT c.id FROM folders c JOIN tree ON c.folder_id = tree.id) \
             SELECT f.folder_id, f.user_id, CAST(SUM(f.size + COALESCE( \
               (SELECT SUM(v.size) FROM file_versions v WHERE v.file_id = f.id), 0)) AS BIGINT) AS bytes \
             FROM files f JOIN tree ON tree.id = f.folder_id GROUP BY f.folder_id, f.user_id"
        )
        .select()
        .await?
        .iter()
        .map(|row| {
            Ok((
                row.try_get("folder_id")?,
                row.try_get("user_id")?,
                row.try_get("bytes")?,
            ))
        })
        .collect()
    }

    /// Dung luong cua cay folder, theo tai khoan dang chiu quota.
    async fn tree_usage(folder_id: u64) -> laravel::Result<HashMap<QuotaAccount, i64>> {
        let mut per_account: HashMap<QuotaAccount, i64> = HashMap::new();
        for (folder_id, user_id, bytes) in Self::tree_bytes(folder_id).await? {
            let entry = per_account
                .entry(Self::account_for(user_id, folder_id).await?)
                .or_insert(0);
            *entry = entry.saturating_add(bytes);
        }
        Ok(per_account)
    }

    /// Giai phong quota cho moi file (ke ca trong thung rac) trong cay folder,
    /// theo tung tai khoan. Goi TRUOC khi xoa vinh vien folder.
    pub async fn release_folder_tree(folder_id: u64) -> laravel::Result<()> {
        let per_account = Self::tree_usage(folder_id).await?;
        db::transaction(async |_tx| {
            for (account, total) in &per_account {
                Self::adjust_account(*account, -*total).await?;
            }
            Ok(())
        })
        .await
    }

    /// Doi cha va ten cua folder (cung mot cau UPDATE vi unique `(folder_id, name)`); vao/ra shared drive thi dung luong cua ca cay chuyen
    /// sang tai khoan moi (Req 14.3). `Some`: drive nhan, hoac mot nguoi tai len khi ra khoi drive,
    /// khong du cho; chua ghi gi.
    pub async fn move_folder_tree(
        folder_id: u64,
        new_parent_id: u64,
        name: &str,
    ) -> laravel::Result<Option<MoveRefused>> {
        db::transaction(async |_tx| {
            let old_drive = Self::drive_for_folder(folder_id).await?;
            let new_drive = Self::drive_for_folder(new_parent_id).await?;
            let before = if old_drive == new_drive {
                None
            } else {
                // Hang quota phai co TRUOC khi doi cha (xem quy uoc o dau file).
                Self::lock_drives([old_drive, new_drive]).await?;
                // Theo thu tu id: hai lan chuyen dong thoi khoa hang quota cung thu tu.
                let mut per_owner: BTreeMap<u64, i64> = BTreeMap::new();
                for (_, user_id, bytes) in Self::tree_bytes(folder_id).await? {
                    let entry = per_owner.entry(user_id).or_insert(0);
                    *entry = entry.saturating_add(bytes);
                }
                for user_id in per_owner.keys() {
                    Self::ensure_row(*user_id).await?;
                }
                let incoming: Vec<(QuotaAccount, i64)> = match new_drive {
                    Some(drive_id) => {
                        let total = per_owner.values().fold(0_i64, |sum, bytes| sum.saturating_add(*bytes));
                        vec![(QuotaAccount::Drive(drive_id), total)]
                    }
                    None => per_owner
                        .into_iter()
                        .map(|(user_id, bytes)| (QuotaAccount::User(user_id), bytes))
                        .collect(),
                };
                for (account, bytes) in incoming {
                    if let Some(refused) = Self::refuse_move(account, bytes).await? {
                        return Ok(Some(refused));
                    }
                }
                Some(Self::tree_usage(folder_id).await?)
            };
            db::query!("UPDATE folders SET folder_id = {new_parent_id}, name = {name} WHERE id = {folder_id}")
                .update()
                .await?;
            if let Some(before) = before {
                for (account, total) in before {
                    Self::adjust_account(account, -total).await?;
                }
                for (account, total) in Self::tree_usage(folder_id).await? {
                    Self::adjust_account(account, total).await?;
                }
            }
            Ok(None)
        })
        .await
    }

    /// Doi folder va ten cua file; doi tai khoan quota thi dung luong (noi dung + phien ban) di
    /// theo. `Some`: tai khoan nhan (drive, hoac nguoi tai len khi ra khoi drive) khong du cho,
    /// chua ghi gi. Goi trong transaction dang giu khoa hang `files` cua file.
    pub async fn move_file(file: &File, folder_id: u64, name: &str) -> laravel::Result<Option<MoveRefused>> {
        let file_id = file.id;
        db::transaction(async |_tx| {
            let from = Self::account_for(file.user_id, file.folder_id).await?;
            let to = Self::account_for(file.user_id, folder_id).await?;
            if from != to {
                Self::lock_drives([from, to].map(|account| match account {
                    QuotaAccount::Drive(id) => Some(id),
                    QuotaAccount::User(_) => None,
                }))
                .await?;
                let total = Self::file_total(file).await?;
                if let Some(refused) = Self::refuse_move(to, total).await? {
                    return Ok(Some(refused));
                }
                Self::adjust_account(from, -total).await?;
                Self::adjust_account(to, total).await?;
            }
            db::query!("UPDATE files SET folder_id = {folder_id}, name = {name} WHERE id = {file_id}")
                .update()
                .await?;
            Ok(None)
        })
        .await
    }

    /// Khoa hang quota cua cac drive lien quan theo thu tu id, TRUOC moi hang quota cua user: chuyen
    /// vao va chuyen ra cung mot drive khong khoa cheo nhau.
    async fn lock_drives(drives: [Option<u64>; 2]) -> laravel::Result<()> {
        let mut ids: Vec<u64> = drives.into_iter().flatten().collect();
        ids.sort_unstable();
        for id in ids {
            Self::lock_account(QuotaAccount::Drive(id)).await?;
        }
        Ok(())
    }

    /// Tao hang quota neu chua co, khoa den het transaction; tra `(quota_bytes, used_bytes)`.
    async fn lock_account(account: QuotaAccount) -> laravel::Result<(i64, i64)> {
        let (table, key, id) = match account {
            QuotaAccount::User(id) => {
                Self::ensure_row(id).await?;
                ("user_quotas", "user_id", id)
            }
            QuotaAccount::Drive(id) => {
                Self::ensure_drive_row(id).await?;
                ("shared_drive_quotas", "shared_drive_id", id)
            }
        };
        db::table(table)
            .select([col("quota_bytes"), col("used_bytes")])
            .filter(col(key).eq(id))
            .lock_for_update()
            .first::<(i64, i64)>()
            .await?
            .ok_or_else(|| laravel::Error::msg("quota account has no quota row"))
    }

    /// `Some` khi tai khoan nhan khong con cho cho `incoming` byte. Khoa hang quota den het
    /// transaction de hai lan chuyen dong thoi khong cung lot qua.
    async fn refuse_move(to: QuotaAccount, incoming: i64) -> laravel::Result<Option<MoveRefused>> {
        let (quota_bytes, used_bytes) = Self::lock_account(to).await?;
        // Thu muc rong van chuyen duoc khi tai khoan nhan da day.
        if incoming <= 0 || !would_exceed(used_bytes, quota_bytes, incoming) {
            return Ok(None);
        }
        Ok(Some(match to {
            QuotaAccount::User(_) => MoveRefused::UploaderFull,
            QuotaAccount::Drive(_) => MoveRefused::DriveFull(QuotaExceeded {
                used_bytes,
                quota_bytes,
            }),
        }))
    }

    /// Admin doi quota (Req 8.1).
    pub async fn set_quota(user_id: u64, quota_bytes: i64) -> laravel::Result<()> {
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
    pub async fn recalculate(user_id: Option<u64>) -> laravel::Result<Vec<(u64, i64)>> {
        db::transaction(async |_tx| {
            let ids: Vec<u64> = match user_id {
                Some(id) => vec![id],
                None => {
                    let rows = db::query!("SELECT id FROM users ORDER BY id").select().await?;
                    let mut ids = Vec::with_capacity(rows.len());
                    for row in rows {
                        ids.push(row.try_get::<u64>("id")?);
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
