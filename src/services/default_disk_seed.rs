//! Seed Default_Disk, shared by the migration 2026_12_10_000200 and boot.
//! Self-contained (only laravel and serde_json): migrations are also compiled
//! by test crates, so this file is included there with #[path].

use laravel::config::filesystems::{DiskConfig, Filesystems};
use laravel::db::{self, Transaction};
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

/// Tạo đúng một Default_Disk từ `FILESYSTEM_DISK` / `AWS_*` nếu bảng `storage_disks`
/// còn trống (Req 1.2, 7.1), ghi qua `tx`: rollback `tx` thì bỏ luôn dòng vừa tạo.
/// Trả về `true` khi đã tạo.
///
/// Migration seed `2026_12_10_000200` gọi thẳng hàm này vì truy vấn qua một kết nối
/// khác không gia nhập giao dịch của migration; test còn chạy các migration trên một
/// kết nối không phải kết nối mặc định, mà SQLite đã giữ khóa ghi từ lúc giao dịch bắt đầu.
pub async fn ensure_default_disk_in(tx: &mut Transaction<'_>) -> laravel::Result<bool> {
    let existing = db::query!(tx, "SELECT COUNT(*) FROM storage_disks")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    if existing > 0 {
        return Ok(false);
    }
    let (name, driver, disk_config) = configured_default();
    let now: Timestamp = laravel::now().into();
    db::query!(
        tx,
        "INSERT INTO storage_disks (name, driver, config, is_default, is_enabled, read_only, \
         health_status, created_at, updated_at) \
         VALUES ({name}, {driver}, {disk_config}, TRUE, TRUE, FALSE, 'online', {now}, {now})"
    )
    .insert()
    .await?;
    Ok(true)
}

/// Như `ensure_default_disk_in`, trong một giao dịch riêng trên kết nối mặc định
/// (lúc khởi động).
pub async fn ensure_default_disk() -> laravel::Result<bool> {
    db::transaction(async |tx| ensure_default_disk_in(tx).await).await
}
