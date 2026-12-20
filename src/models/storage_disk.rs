use laravel::db::{self, col, values};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

/// Mot Storage_Disk (Req 1.1). `config` la JSON theo driver; secret khong
/// bao gio duoc tra ra API/log. `driver` = "local" | "s3";
/// `health_status` = "online" | "degraded" | "offline".
#[model(table = "storage_disks")]
pub struct StorageDisk {
    pub id: u64,
    pub name: String,
    pub driver: String,
    pub config: serde_json::Value,
    pub is_default: bool,
    pub is_enabled: bool,
    pub read_only: bool,
    pub health_status: String,
    pub health_message: Option<String>,
    pub health_checked_at: Option<Timestamp>,
    /// `hot` | `cold` (P6): chunk cu, lau khong doc chuyen sang disk `cold`.
    #[default]
    pub tier: String,
    /// Gioi han dung luong LaraNAS duoc luu len disk; `None` = khong gioi han.
    pub quota_bytes: Option<i64>,
    /// Loai nguon (`minio`, `rustfs`, `r2`, ...): chon cach doc dung luong that.
    pub provider: Option<String>,
    /// Tham so API dung luong cua nha cung cap; token luon o dang ma hoa.
    pub provider_config: Option<serde_json::Value>,
    /// `storage` | `cache` (o local lam cache cho o tu xa SFTP/FTP/WebDAV).
    #[default]
    pub role: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(StorageDisk)]
pub struct StorageDiskFactory;

impl StorageDiskFactory {
    /// Online, enabled, writable local disk. The mount path is a placeholder; use
    /// `local(path)` when the test touches files.
    fn definition(fake: &mut Faker) -> impl IntoCreate<StorageDisk> {
        create!(StorageDisk {
            name: fake.unique().slug(),
            driver: "local".to_string(),
            config: serde_json::json!({ "mount_path": "storage/app/test-disk" }),
            is_default: false,
            is_enabled: true,
            read_only: false,
            health_status: "online".to_string(),
        })
    }

    pub fn local(self, path: impl Into<String>) -> Self {
        let path = path.into();
        self.state(move |disk, _| disk.driver("local").config(serde_json::json!({ "mount_path": path })))
    }

    /// S3 disk that reads credentials from env, like the seeded Default_Disk.
    pub fn s3(self) -> Self {
        self.state(|disk, _| {
            disk.driver("s3").config(serde_json::json!({
                "bucket": "test-bucket",
                "region": "us-east-1",
                "endpoint": null,
                "path_style": false,
                "public_url": null,
                "credentials_from_env": true,
            }))
        })
    }

    /// Becomes the only default disk (the migration seeds one, so the others are demoted).
    pub fn default_disk(self) -> Self {
        self.state(|disk, _| disk.is_default(true))
            .after_creating(|disk| async move {
                db::table("storage_disks")
                    .filter(col("id").ne(disk.id))
                    .update(values! { is_default: false })
                    .await?;
                Ok(())
            })
    }

    /// SFTP disk pointing at a closed local port, so a real connection fails fast. Tests serve it
    /// from memory with `remote_disk::fake(disk.id)`.
    pub fn sftp(self) -> Self {
        self.state(|disk, _| {
            disk.driver("sftp").config(serde_json::json!({
                "host": "127.0.0.1",
                "port": 1,
                "username": "laranas-test",
                "root": "",
                "known_hosts": "accept",
            }))
        })
    }

    /// Local disk that caches remote disks.
    pub fn cache(self) -> Self {
        self.state(|disk, _| disk.role("cache"))
    }

    pub fn offline(self) -> Self {
        self.state(|disk, _| {
            disk.health_status("offline")
                .health_message(Some("offline".to_string()))
        })
    }

    pub fn disabled(self) -> Self {
        self.state(|disk, _| disk.is_enabled(false))
    }

    pub fn read_only(self) -> Self {
        self.state(|disk, _| disk.read_only(true))
    }
}
