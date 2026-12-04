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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_boundaries() {
        assert_eq!(disk_status(0.0), STATUS_OK);
        assert_eq!(disk_status(69.999), STATUS_OK);
        assert_eq!(disk_status(70.0), STATUS_WARNING);
        assert_eq!(disk_status(90.0), STATUS_WARNING);
        assert_eq!(disk_status(90.001), STATUS_ERROR);
        assert_eq!(disk_status(100.0), STATUS_ERROR);
        assert_eq!(disk_status(f64::NAN), STATUS_ERROR);
    }

    #[test]
    fn percent_from_bytes() {
        assert_eq!(used_percent(0, 0), 0.0);
        assert_eq!(used_percent(100, 30), 70.0);
        assert_eq!(used_percent(100, 200), 0.0);
        assert_eq!(DiskInfo::from_bytes(100, 10).status, STATUS_WARNING);
        assert_eq!(DiskInfo::from_bytes(1000, 99).status, STATUS_ERROR);
    }
}
