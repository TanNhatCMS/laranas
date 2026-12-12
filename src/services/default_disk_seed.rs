//! Seed Default_Disk, shared by the migration 2026_12_10_000200 and boot.
//! Self-contained (only laravel and serde_json): migrations are also compiled
//! by test crates, so this file is included there with #[path].

use laravel::config::filesystems::{DiskConfig, Filesystems};
use laravel::db::{self, values};
use laravel::time::Timestamp;
use serde_json::{Value, json};

/// Ten, driver va config cua Default_Disk theo `FILESYSTEM_DISK` / `AWS_*`
/// hien tai. Khong co secret S3: disk doc khoa tu env (`credentials_from_env`).
pub fn configured_default() -> (String, &'static str, Value) {
    let config = laravel::config();
    let filesystems = config.section::<Filesystems>();
    let name = filesystems.default.clone();
    let (driver, disk_config) = match filesystems.disks.get(&name) {
        Some(DiskConfig::S3(disk)) => (
            "s3",
            json!({
                "bucket": disk.bucket,
                "region": disk.region,
                "endpoint": disk.endpoint,
                "path_style": disk.path_style,
                "public_url": disk.public_url,
                "credentials_from_env": true,
            }),
        ),
        Some(DiskConfig::Local(disk)) => ("local", json!({ "mount_path": disk.root.to_string_lossy() })),
        _ => ("local", Value::Object(Default::default())),
    };
    (name, driver, disk_config)
}

/// Tao dung mot Default_Disk tu `FILESYSTEM_DISK` / `AWS_*` neu bang
/// `storage_disks` con trong (Req 1.2, 7.1). Tra ve `true` khi da tao.
/// Dung chung cho migration seed `2026_12_10_000200` va luc khoi dong.
pub async fn ensure_default_disk() -> laravel::Result<bool> {
    let existing = db::query!("SELECT COUNT(*) FROM storage_disks")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    if existing > 0 {
        return Ok(false);
    }
    let (name, driver, disk_config) = configured_default();
    let now: Timestamp = laravel::now().into();
    db::table("storage_disks")
        .insert(values! {
            name: name,
            driver: driver,
            config: disk_config,
            is_default: true,
            is_enabled: true,
            read_only: false,
            health_status: "online",
            created_at: now,
            updated_at: now,
        })
        .await?;
    Ok(true)
}
