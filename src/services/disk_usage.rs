//! Disk_Usage cua Storage_Disk (Req 2.1-2.4, 2.6-2.8, 3.9).
//!
//! - `local`: `total`/`free` tu phan vung chua Mount_Path (`fs4::statvfs`,
//!   chay tren Windows va Linux), `used = total - free`.
//! - `s3`: `total`/`free` la `None`, `used` = tong `files.size` cua disk.
//! - `files.disk_id = NULL` la Default_Disk.
//! - Ket qua duoc dem toi da 60 giay moi disk.
//! - Canh bao do khi `free < 5%`: gui thong bao trong app (`DiskLowSpace`) cho moi
//!   Admin va ghi `activity_log` (nguon su that cho gioi han 24 gio).
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use laravel::db;
use laravel::notification;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::StorageDisk;
use crate::notifications::DiskLowSpace;
use crate::services::activity_log::ActivityLogService;
use crate::services::disk_capacity;
use crate::services::disk_registry::DiskConfig;
use crate::services::permissions;

/// Thoi gian dem toi da cua mot ket qua Disk_Usage.
pub const CACHE_TTL: Duration = Duration::from_secs(60);
/// Khoang cach toi thieu giua hai thong bao cua cung mot disk.
const ALERT_INTERVAL_SECONDS: i64 = 24 * 60 * 60;

pub const SUBJECT_TYPE_DISK: &str = "StorageDisk";
pub const ACTION_DISK_LOW_SPACE: &str = "disk_low_space";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DiskUsage {
    pub total: Option<u64>,
    pub free: Option<u64>,
    pub used: u64,
    pub files_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UsageLevel {
    Ok,
    Yellow,
    Red,
}

/// Red khi `free < 5%` cua `total`, yellow khi `5% <= free < 10%`.
/// `total == 0` (khong biet dung luong) -> `Ok`.
pub fn classify(total: u64, free: u64) -> UsageLevel {
    if total == 0 {
        return UsageLevel::Ok;
    }
    let free = u128::from(free.min(total)) * 100;
    let total = u128::from(total);
    if free < total * 5 {
        UsageLevel::Red
    } else if free < total * 10 {
        UsageLevel::Yellow
    } else {
        UsageLevel::Ok
    }
}

/// Trang thai SMART doc qua `smartctl` (Req 3.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SmartInfo {
    pub passed: Option<bool>,
    pub temperature_celsius: Option<i64>,
    pub reallocated_sectors: Option<i64>,
}

type Cache = Mutex<HashMap<u64, (Instant, DiskUsage)>>;

static CACHE: LazyLock<Cache> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn cached(disk_id: u64) -> Option<DiskUsage> {
    let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache
        .get(&disk_id)
        .filter(|(at, _)| at.elapsed() < CACHE_TTL)
        .map(|(_, usage)| *usage)
}

fn store(disk_id: u64, usage: DiskUsage) {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.insert(disk_id, (Instant::now(), usage));
}

/// Bo dem cua mot disk (dung khi doi cau hinh hoac sau khi di chuyen du lieu).
pub fn invalidate(disk_id: u64) {
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).remove(&disk_id);
}

/// Disk_Usage cua mot disk, dem toi da 60 giay.
pub async fn usage(disk: &StorageDisk) -> laravel::Result<DiskUsage> {
    if let Some(hit) = cached(disk.id) {
        return Ok(hit);
    }
    let (used_by_files, files_count) = files_totals(disk).await?;
    let result = match DiskConfig::from_json(&disk.driver, &disk.config)? {
        DiskConfig::Local(local) => {
            let path = local.mount_path;
            let space = tokio::task::spawn_blocking(move || partition_space(Path::new(&path)))
                .await
                .map_err(|e| laravel::Error::msg(format!("disk space task failed: {e}")))?;
            match space {
                Some((total, free)) => DiskUsage {
                    total: Some(total),
                    free: Some(free),
                    used: total.saturating_sub(free),
                    files_count,
                },
                None => DiskUsage {
                    total: None,
                    free: None,
                    used: used_by_files,
                    files_count,
                },
            }
        }
        // SFTP and FTP report no free space; the admin sets `quota_bytes` and LaraNAS counts its own files.
        DiskConfig::Sftp(_) | DiskConfig::Ftp(_) => DiskUsage {
            total: None,
            free: None,
            used: used_by_files,
            files_count,
        },
        DiskConfig::S3(_) | DiskConfig::Webdav(_) => match disk_capacity::fetch(disk).await {
            Some(space) => DiskUsage {
                total: space.total,
                free: space.free,
                used: space.used.unwrap_or(used_by_files),
                files_count,
            },
            None => DiskUsage {
                total: None,
                free: None,
                used: used_by_files,
                files_count,
            },
        },
    };
    store(disk.id, result);
    if let (Some(total), Some(free)) = (result.total, result.free)
        && classify(total, free) == UsageLevel::Red
    {
        notify_low_space(disk, total, free).await;
    }
    Ok(result)
}

/// Free bytes of the partition that holds `path`.
pub async fn free_space(path: PathBuf) -> laravel::Result<Option<u64>> {
    let space = tokio::task::spawn_blocking(move || partition_space(&path))
        .await
        .map_err(|e| laravel::Error::msg(format!("disk space task failed: {e}")))?;
    Ok(space.map(|(_, free)| free))
}

/// `(total, free)` cua phan vung chua `path`; thu muc chua co thi do thu muc cha.
fn partition_space(path: &Path) -> Option<(u64, u64)> {
    let mut probe = path;
    while !probe.exists() {
        match probe.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => probe = parent,
            _ => return None,
        }
    }
    match fs4::statvfs(probe) {
        Ok(stats) => Some((stats.total_space(), stats.available_space())),
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "cannot read partition space");
            None
        }
    }
}

/// Tong `files.size` ma LaraNAS dang luu tren disk (dung de so voi `quota_bytes`).
pub async fn stored_bytes(disk: &StorageDisk) -> laravel::Result<u64> {
    Ok(files_totals(disk).await?.0)
}
/// `(tong files.size, so file)` cua disk; `disk_id = NULL` tinh cho Default_Disk.
async fn files_totals(disk: &StorageDisk) -> laravel::Result<(u64, u64)> {
    let disk_id = i64::try_from(disk.id).unwrap_or(i64::MAX);
    let default_flag: i64 = i64::from(disk.is_default);
    let row = db::query!(
        "SELECT CAST(COALESCE(SUM(size), 0) AS BIGINT) AS used, COUNT(*) AS n FROM files \
         WHERE disk_id = {disk_id} OR ({default_flag} = 1 AND disk_id IS NULL)"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::Error::msg("disk totals query returned no row"))?;
    let used = u64::try_from(row.try_get::<i64>("used")?).unwrap_or(0);
    let count = u64::try_from(row.try_get::<i64>("n")?).unwrap_or(0);
    Ok((used, count))
}

/// Co duoc gui canh bao moi khong: chua tung gui, hoac lan gui truoc cach `now` >= 24 gio.
pub fn should_alert(last_alert_at: Option<Timestamp>, now: Timestamp) -> bool {
    last_alert_at.is_none_or(|last| now.as_second() - last.as_second() >= ALERT_INTERVAL_SECONDS)
}

/// Gui canh bao cho moi Admin, toi da mot lan moi 24 gio moi disk (Req 2.8).
async fn notify_low_space(disk: &StorageDisk, total: u64, free: u64) {
    if let Err(error) = try_notify_low_space(disk, total, free).await {
        tracing::warn!(%error, disk_id = disk.id, "low disk space alert failed");
    }
}

async fn try_notify_low_space(disk: &StorageDisk, total: u64, free: u64) -> laravel::Result<()> {
    let disk_id = disk.id;
    let now: Timestamp = laravel::now().into();
    let subject_id = disk_id.to_string();
    let last_rows = db::query!(
        "SELECT created_at FROM activity_log WHERE subject_type = {SUBJECT_TYPE_DISK} \
         AND subject_id = {subject_id} AND description = {ACTION_DISK_LOW_SPACE} \
         ORDER BY created_at DESC LIMIT 1"
    )
    .select()
    .await?;
    let last_alert_at = match last_rows.first() {
        Some(row) => Some(row.try_get::<Timestamp>("created_at")?),
        None => None,
    };
    if !should_alert(last_alert_at, now) {
        return Ok(());
    }
    let admin_users = permissions::users_with_role("admin").await?;
    if admin_users.is_empty() {
        return Ok(());
    }
    let admins: Vec<u64> = admin_users.iter().map(|u| u.id).collect();
    let free_percent = free as f64 / total as f64 * 100.0;
    notification::to(admin_users.as_slice())
        .send(DiskLowSpace {
            disk_name: disk.name.clone(),
            free_percent,
        })
        .await?;
    let properties: Value = json!({ "free": free, "total": total, "recipients": admins });
    ActivityLogService::record_subject(
        None,
        ACTION_DISK_LOW_SPACE,
        SUBJECT_TYPE_DISK,
        disk_id,
        Some(properties),
    )
    .await;
    Ok(())
}

/// Thiet bi khoi khai bao trong `config.block_device` (chi disk `local`).
fn block_device(disk: &StorageDisk) -> Option<String> {
    if disk.driver != "local" {
        return None;
    }
    disk.config
        .get("block_device")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|d| !d.is_empty() && !d.starts_with('-'))
        .map(str::to_string)
}

/// Doc SMART qua `smartctl`. `None` khi disk khong khai bao thiet bi khoi,
/// `smartctl` khong co, hoac dau ra khong doc duoc (khong phai loi).
pub async fn smart(disk: &StorageDisk) -> Option<SmartInfo> {
    let device = block_device(disk)?;
    let output = tokio::task::spawn_blocking(move || {
        std::process::Command::new("smartctl")
            .args(["--json", "--health", "--attributes", "--nocheck=standby"])
            .arg(&device)
            .output()
    })
    .await
    .ok()?
    .ok()?;
    // Ma thoat cua smartctl la bitmask (khong 0 van co the co du lieu hop le).
    parse_smart(&output.stdout)
}

pub fn parse_smart(stdout: &[u8]) -> Option<SmartInfo> {
    let value: Value = serde_json::from_slice(stdout).ok()?;
    let passed = value.pointer("/smart_status/passed").and_then(Value::as_bool);
    let temperature_celsius = value.pointer("/temperature/current").and_then(Value::as_i64);
    let reallocated_sectors = value
        .pointer("/ata_smart_attributes/table")
        .and_then(Value::as_array)
        .and_then(|table| table.iter().find(|a| a.get("id").and_then(Value::as_i64) == Some(5)))
        .and_then(|a| a.pointer("/raw/value"))
        .and_then(Value::as_i64);
    if passed.is_none() && temperature_celsius.is_none() && reallocated_sectors.is_none() {
        return None;
    }
    Some(SmartInfo {
        passed,
        temperature_celsius,
        reallocated_sectors,
    })
}
