//! Giam sat suc khoe Storage_Disk (Req 3.1-3.7).
//!
//! - `classify` / `should_notify` la ham thuan (khong I/O) de test truc tiep.
//! - `check_one` ghi/doc/xoa mot tep thu duoi `.laranas-health` (local: trong
//!   `mount_path`; s3: tien to `.laranas-health/`), do thoi gian, luu
//!   `health_status`/`health_message`/`health_checked_at`.
//! - Chua co `Notification_Center` (Req 11): canh bao Admin ghi vao
//!   `activity_log` (xem design "Co che tam thoi"), chi khi `online` chuyen
//!   sang `offline`/`degraded`.
use std::time::{Duration, Instant};

use laravel::db::{self, col, values};
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::StorageDisk;
use crate::services::activity_log::ActivityLogService;
use crate::services::disk_registry::framework_disk;
use crate::services::{messages, permissions};

/// Qua nguong nay thi probe thanh cong van tinh la `degraded` (Req 3.5).
pub const DEGRADED_THRESHOLD: Duration = Duration::from_millis(2000);

const HEALTH_DIR: &str = ".laranas-health";
const SUBJECT_TYPE_DISK: &str = "StorageDisk";
const ACTION_DEGRADED: &str = "disk_health_degraded";
const ACTION_OFFLINE: &str = "disk_health_offline";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthStatus {
    Online,
    Degraded,
    Offline,
}

impl HealthStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Degraded => "degraded",
            Self::Offline => "offline",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "online" => Some(Self::Online),
            "degraded" => Some(Self::Degraded),
            "offline" => Some(Self::Offline),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthResult {
    pub status: HealthStatus,
    pub message: Option<String>,
    pub elapsed: Duration,
}

/// Probe that bai -> Offline; thanh cong nhung > 2000 ms -> Degraded; con lai Online.
pub fn classify(probe_ok: bool, elapsed: Duration) -> HealthStatus {
    if !probe_ok {
        HealthStatus::Offline
    } else if elapsed > DEGRADED_THRESHOLD {
        HealthStatus::Degraded
    } else {
        HealthStatus::Online
    }
}

/// Chi bao Admin khi `online` chuyen sang `offline`/`degraded` (Req 3.7).
/// Khong bao khi khong doi, khi hoi phuc, hay khi chuyen giua offline va degraded.
pub fn should_notify(prev: HealthStatus, next: HealthStatus) -> bool {
    prev == HealthStatus::Online && next != HealthStatus::Online
}

pub struct DiskHealthService;

impl DiskHealthService {
    /// Kiem tra tung disk dang bat; loi cua mot disk khong chan cac disk con lai.
    pub async fn check_all_enabled() -> laravel::Result<()> {
        let disks = StorageDisk::query()
            .filter(StorageDisk::is_enabled.eq(true))
            .order_by(StorageDisk::id)
            .get()
            .await?;
        for disk in disks {
            if let Err(err) = Self::check_one(&disk).await {
                tracing::warn!(disk_id = disk.id, error = %err, "disk health check failed to complete");
            }
        }
        Ok(())
    }

    pub async fn check_one(disk: &StorageDisk) -> laravel::Result<HealthResult> {
        let started = Instant::now();
        let probe = Self::probe(disk).await;
        let elapsed = started.elapsed();
        let status = classify(probe.is_ok(), elapsed);
        let message = match (&probe, status) {
            (Err(err), _) => Some(messages::disk_probe_failed(err)),
            (Ok(()), HealthStatus::Degraded) => Some(messages::disk_probe_slow(elapsed.as_millis())),
            (Ok(()), _) => None,
        };

        let now: Timestamp = laravel::now().into();
        db::table("storage_disks")
            .filter(col("id").eq(disk.id))
            .update(values! {
                health_status: status.as_str().to_string(),
                health_message: message.clone(),
                health_checked_at: now,
                updated_at: now,
            })
            .await?;

        let prev = HealthStatus::parse(&disk.health_status).unwrap_or(HealthStatus::Online);
        if should_notify(prev, status) {
            Self::notify_admins(disk, status, message.as_deref()).await;
        }
        Ok(HealthResult {
            status,
            message,
            elapsed,
        })
    }

    /// Ghi, doc lai roi xoa mot tep thu tren disk (local hoac s3).
    async fn probe(disk: &StorageDisk) -> Result<(), String> {
        if crate::services::disk_registry::is_remote_driver(&disk.driver) {
            return crate::services::remote_disk::probe(disk).await;
        }
        let fs = framework_disk(disk).map_err(|e| e.to_string())?;
        let key = format!("{HEALTH_DIR}/{}", uuid::Uuid::new_v4());
        let payload = "laranas-health";
        fs.put(&key, payload).await.map_err(|e| e.to_string())?;
        let read = fs.get(&key).await.map_err(|e| e.to_string());
        let removed = fs.delete(&key).await.map_err(|e| e.to_string());
        let bytes = read?;
        if bytes.as_ref() != payload.as_bytes() {
            return Err("Nội dung tệp thử đọc lại không khớp.".to_string());
        }
        removed
    }

    async fn notify_admins(disk: &StorageDisk, status: HealthStatus, message: Option<&str>) {
        let recipients = match permissions::users_with_role("admin").await {
            Ok(users) => users.into_iter().map(|u| u.id).collect::<Vec<u64>>(),
            Err(err) => {
                tracing::warn!(disk_id = disk.id, error = %err, "cannot load admins for disk health alert");
                Vec::new()
            }
        };
        let action = if status == HealthStatus::Offline {
            ACTION_OFFLINE
        } else {
            ACTION_DEGRADED
        };
        let properties = json!({
            "disk_name": disk.name,
            "previous": disk.health_status,
            "current": status.as_str(),
            "message": message,
            "recipients": recipients,
            "text": messages::disk_health_changed(&disk.name, status.as_str()),
        });
        ActivityLogService::record_subject(None, action, SUBJECT_TYPE_DISK, disk.id, Some(properties)).await;
    }
}
