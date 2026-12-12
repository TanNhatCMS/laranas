//! Dashboard admin (Req 13.5, 13.6): tong user / file / folder, tong byte da
//! dung va dung luong trong cua o dia luu tru.
//!
//! Quy uoc dem: `total_files` va `total_used_bytes` tinh ca file trong thung
//! rac (chua xoa vinh vien, van chiem o dia) va ca File_Version, khop voi
//! `QuotaService::compute_used`. `total_folders` dem moi hang `folders`.
use laravel::db;
use serde_json::{Value, json};

use crate::services::quota::parse_size;

/// Duoi 70 %: `ok`.
pub const WARNING_THRESHOLD_PERCENT: f64 = 70.0;
/// Tren 90 % (khong gom 90): `error`.
pub const ERROR_THRESHOLD_PERCENT: f64 = 90.0;

pub const STATUS_OK: &str = "ok";
pub const STATUS_WARNING: &str = "warning";
pub const STATUS_ERROR: &str = "error";

/// Thu muc mac dinh cua disk `local` (xem `laravel-rust-core` filesystems).
/// Ghi de bang bien moi truong `DASHBOARD_DISK_PATH` (vd mount rieng cua NAS).
const DEFAULT_DISK_PATH: &str = "storage/app/private";

/// Anh xa phan tram dung luong -> trang thai (ham thuan tuy).
///
/// Bien (moi gia tri chi thuoc dung mot trang thai):
/// - `percent < 70`          -> `ok`
/// - `70 <= percent <= 90`   -> `warning` (70 va 90 deu la `warning`)
/// - `percent > 90`          -> `error`
///
/// `NaN` khong so sanh duoc nen coi la `error` (khong the xac nhan an toan).
pub fn disk_status(percent: f64) -> &'static str {
    if percent.is_nan() || percent > ERROR_THRESHOLD_PERCENT {
        STATUS_ERROR
    } else if percent >= WARNING_THRESHOLD_PERCENT {
        STATUS_WARNING
    } else {
        STATUS_OK
    }
}

/// Phan tram da dung = `(total - free) / total * 100`, ep vao `[0, 100]`.
/// `total == 0` (khong doc duoc dung luong) -> 0.
pub fn used_percent(total_bytes: u64, free_bytes: u64) -> f64 {
    if total_bytes == 0 {
        return 0.0;
    }
    let used = total_bytes.saturating_sub(free_bytes);
    (used as f64 / total_bytes as f64 * 100.0).clamp(0.0, 100.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiskInfo {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_percent: f64,
    pub status: &'static str,
}

impl DiskInfo {
    pub fn from_bytes(total_bytes: u64, free_bytes: u64) -> Self {
        let used_percent = used_percent(total_bytes, free_bytes);
        Self {
            total_bytes,
            free_bytes,
            used_percent,
            status: disk_status(used_percent),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dashboard {
    pub total_users: i64,
    pub total_files: i64,
    pub total_folders: i64,
    pub total_used_bytes: i64,
    /// `None` khi khong doc duoc dung luong o dia (da ghi warning).
    pub disk: Option<DiskInfo>,
}

impl Dashboard {
    /// Trang thai tong: trang thai o dia; khong doc duoc o dia -> `error`.
    pub fn status(&self) -> &'static str {
        self.disk.map_or(STATUS_ERROR, |d| d.status)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "total_users": self.total_users,
            "total_files": self.total_files,
            "total_folders": self.total_folders,
            "total_used_bytes": self.total_used_bytes,
            "disk_total_bytes": self.disk.map(|d| d.total_bytes),
            "disk_free_bytes": self.disk.map(|d| d.free_bytes),
            "disk_used_percent": self.disk.map(|d| d.used_percent),
            "status": self.status(),
        })
    }
}

pub struct DashboardService;

impl DashboardService {
    pub async fn collect() -> laravel::Result<Dashboard> {
        Ok(Dashboard {
            total_users: Self::count("users").await?,
            total_files: Self::count("files").await?,
            total_folders: Self::count("folders").await?,
            total_used_bytes: Self::total_used_bytes().await?,
            disk: Self::disk_info(),
        })
    }

    async fn count(table: &str) -> laravel::Result<i64> {
        // Ten bang la hang so noi bo (khong nhan tu input).
        let value = match table {
            "users" => db::query!("SELECT COUNT(*) FROM users").scalar::<i64>().await?,
            "files" => db::query!("SELECT COUNT(*) FROM files").scalar::<i64>().await?,
            _ => db::query!("SELECT COUNT(*) FROM folders").scalar::<i64>().await?,
        };
        Ok(value.unwrap_or(0))
    }

    /// Tong `files.size` + `file_versions.size` (chuoi khong hop le tinh 0).
    pub async fn total_used_bytes() -> laravel::Result<i64> {
        let mut total: i64 = 0;
        for row in db::query!("SELECT id, size FROM files").select().await? {
            let id: u64 = row.try_get("id")?;
            let size: String = row.try_get("size")?;
            total = total.saturating_add(parse_size(id, &size));
        }
        for row in db::query!("SELECT file_id, size FROM file_versions").select().await? {
            let file_id: u64 = row.try_get("file_id")?;
            let size: String = row.try_get("size")?;
            total = total.saturating_add(parse_size(file_id, &size));
        }
        Ok(total)
    }

    fn disk_info() -> Option<DiskInfo> {
        let configured = std::env::var("DASHBOARD_DISK_PATH").ok().filter(|p| !p.is_empty());
        let path = configured.as_deref().unwrap_or(DEFAULT_DISK_PATH);
        // Thu muc luu tru co the chua duoc tao: do tren thu muc cha co that.
        let mut probe = std::path::Path::new(path);
        while !probe.exists() {
            match probe.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => probe = parent,
                _ => {
                    probe = std::path::Path::new(".");
                    break;
                }
            }
        }
        match fs4::statvfs(probe) {
            Ok(stats) => Some(DiskInfo::from_bytes(stats.total_space(), stats.available_space())),
            Err(error) => {
                tracing::warn!(%error, path, "cannot read disk space for the dashboard");
                None
            }
        }
    }
}

/// Trang `/dashboard`: so lieu theo vai tro. Member chi thay du lieu cua minh;
/// manager them so lieu toan nhom (lien ket chia se, dang nhap, tai len);
/// admin them `collect()` va thong ke he thong.
pub struct RoleDashboard;

impl RoleDashboard {
    /// So lieu ca nhan cua `user_id`.
    pub async fn personal(user_id: u64) -> laravel::Result<Value> {
        let usage = crate::services::quota::QuotaService::usage(user_id).await?;
        let uid = user_id.to_string();
        let mut by_type = Vec::new();
        for row in db::query!(
            "SELECT type, COUNT(*) AS n FROM files WHERE user_id = {user_id} AND deleted_at IS NULL \
             GROUP BY type ORDER BY n DESC"
        )
        .select()
        .await?
        {
            by_type.push(json!({ "type": row.try_get::<String>("type")?, "count": row.try_get::<i64>("n")? }));
        }
        let mut recent_files = Vec::new();
        for row in db::query!(
            "SELECT id, name, type, size, updated_at \
             FROM files WHERE user_id = {user_id} AND deleted_at IS NULL ORDER BY updated_at DESC, id DESC LIMIT 5"
        )
        .select()
        .await?
        {
            let id: u64 = row.try_get("id")?;
            let size: String = row.try_get("size")?;
            recent_files.push(json!({
                "id": id,
                "name": row.try_get::<Option<String>>("name")?,
                "type": row.try_get::<String>("type")?,
                "size": parse_size(id, &size),
                "updated_at": row.try_get::<laravel::time::Timestamp>("updated_at")?,
            }));
        }
        let active_share_links = db::query!(
            "SELECT COUNT(*) FROM share_links WHERE created_by = {user_id} AND revoked_at IS NULL \
             AND (expires_at IS NULL OR expires_at > NOW())"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        let starred = db::query!("SELECT COUNT(*) FROM file_stars WHERE user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let since = laravel::time::Timestamp::from(laravel::now()).as_second() - 30 * 86_400;
        let logins = db::query!(
            "SELECT COUNT(*) FILTER (WHERE successful) AS ok, COUNT(*) FILTER (WHERE NOT successful) AS failed \
             FROM suspicious_login_attempts WHERE user_id = {uid} AND observed_at >= {since}"
        )
        .select_one()
        .await?;
        let (logins_ok, logins_failed) = match logins {
            Some(row) => (row.try_get::<i64>("ok")?, row.try_get::<i64>("failed")?),
            None => (0, 0),
        };
        Ok(json!({
            "used_bytes": usage.used_bytes,
            "quota_bytes": usage.quota_bytes,
            "file_count": usage.file_count,
            "files_by_type": by_type,
            "recent_files": recent_files,
            "active_share_links": active_share_links,
            "starred": starred,
            "logins_30d": { "successful": logins_ok, "failed": logins_failed },
        }))
    }

    /// So lieu toan nhom cho manager va admin.
    pub async fn team() -> laravel::Result<Value> {
        let links = db::query!(
            "SELECT COUNT(*) FILTER (WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > NOW())) AS active, \
             COUNT(*) FILTER (WHERE revoked_at IS NOT NULL) AS revoked, \
             COUNT(*) FILTER (WHERE revoked_at IS NULL AND expires_at <= NOW()) AS expired \
             FROM share_links"
        )
        .select_one()
        .await?;
        let share_links = match links {
            Some(row) => json!({
                "active": row.try_get::<i64>("active")?,
                "revoked": row.try_get::<i64>("revoked")?,
                "expired": row.try_get::<i64>("expired")?,
            }),
            None => json!({ "active": 0, "revoked": 0, "expired": 0 }),
        };

        let mut logins_7d = Vec::new();
        for row in db::query!(
            "SELECT d::date::text AS day, \
             COUNT(a.id) FILTER (WHERE a.successful) AS ok, \
             COUNT(a.id) FILTER (WHERE NOT a.successful) AS failed, \
             COUNT(a.id) FILTER (WHERE a.blocked) AS blocked \
             FROM generate_series(CURRENT_DATE - 6, CURRENT_DATE, interval '1 day') AS g(d) \
             LEFT JOIN suspicious_login_attempts a \
               ON to_timestamp(a.observed_at)::date = d::date \
             GROUP BY d ORDER BY d"
        )
        .select()
        .await?
        {
            logins_7d.push(json!({
                "day": row.try_get::<String>("day")?,
                "successful": row.try_get::<i64>("ok")?,
                "failed": row.try_get::<i64>("failed")?,
                "blocked": row.try_get::<i64>("blocked")?,
            }));
        }

        let mut uploads_7d = Vec::new();
        for row in db::query!(
            "SELECT d::date::text AS day, COUNT(f.id) AS n \
             FROM generate_series(CURRENT_DATE - 6, CURRENT_DATE, interval '1 day') AS g(d) \
             LEFT JOIN files f ON f.created_at::date = d::date \
             GROUP BY d ORDER BY d"
        )
        .select()
        .await?
        {
            uploads_7d.push(json!({ "day": row.try_get::<String>("day")?, "count": row.try_get::<i64>("n")? }));
        }

        let mut top_uploaders = Vec::new();
        for row in db::query!(
            "SELECT u.id, u.name, u.username, COUNT(f.id) AS n FROM files f JOIN users u ON u.id = f.user_id \
             WHERE f.created_at >= NOW() - interval '30 days' \
             GROUP BY u.id, u.name, u.username ORDER BY n DESC, u.id LIMIT 5"
        )
        .select()
        .await?
        {
            top_uploaders.push(json!({
                "id": row.try_get::<u64>("id")?,
                "name": row.try_get::<String>("name")?,
                "username": row.try_get::<String>("username")?,
                "files": row.try_get::<i64>("n")?,
            }));
        }

        Ok(json!({
            "share_links": share_links,
            "logins_7d": logins_7d,
            "uploads_7d": uploads_7d,
            "top_uploaders": top_uploaders,
        }))
    }

    /// So lieu he thong cho admin: `collect()` + so user theo vai tro + so o dia.
    pub async fn system() -> laravel::Result<Value> {
        let mut value = DashboardService::collect().await?.to_json();
        let model_type = crate::services::permissions::MODEL_TYPE;
        let roles = db::query!(
            "SELECT COUNT(DISTINCT m.model_id) FILTER (WHERE r.name = 'admin') AS admins, \
             COUNT(DISTINCT m.model_id) FILTER (WHERE r.name = 'manager') AS managers \
             FROM model_has_roles m JOIN roles r ON r.id = m.role_id \
             WHERE r.guard_name = 'api' AND m.model_type = {model_type}"
        )
        .select_one()
        .await?;
        let (admins, managers) = match roles {
            Some(row) => (row.try_get::<i64>("admins")?, row.try_get::<i64>("managers")?),
            None => (0, 0),
        };
        value["admins"] = json!(admins);
        value["managers"] = json!(managers);
        value["storage_disks"] = json!(
            db::query!("SELECT COUNT(*) FROM storage_disks")
                .scalar::<i64>()
                .await?
                .unwrap_or(0)
        );
        Ok(value)
    }
}
