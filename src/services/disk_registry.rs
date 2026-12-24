use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use laravel::config::app::App;
use laravel::config::filesystems::{DiskConfig as FrameworkDiskConfig, Filesystems, LocalDisk, S3Disk};
use laravel::container::Container;
use laravel::crypt::Encrypter;
use laravel::storage::{self, Disk, StorageManager};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::time::Timestamp;

use crate::models::StorageDisk;
use crate::services::activity_log::{ACTION_UPDATED, ActivityLogService, SUBJECT_TYPE_STORAGE_DISK};
use crate::services::chunk_tier::{TIER_COLD, TIER_HOT};
use crate::services::default_disk_seed::configured_default;
pub use crate::services::default_disk_seed::ensure_default_disk;
use crate::services::disk_usage::{self, DiskUsage};
use crate::services::remote_disk;
pub use crate::services::remote_disk::DiskHandle;
use crate::services::storage::StorageError;
use crate::services::{ftp_disk, media_disks, messages, webdav_disk};

/// Bien moi truong gioi han thu muc goc cho `mount_path` cua disk local.
/// `.env` khong duoc export vao process env nen bien nay phai nam trong env that.
pub const MAX_LOCAL_MOUNT_ROOT_ENV: &str = "DISKS_MAX_LOCAL_MOUNT_ROOT";

#[derive(Debug, Error)]
pub enum DiskError {
    #[error("{0}")]
    InvalidMountPath(String),
    #[error("{0}")]
    ConnectionFailed(String),
    #[error("Ổ đĩa còn {0} tệp.")]
    HasFiles(i64),
    #[error("Không thể xóa ổ đĩa mặc định.")]
    IsDefault,
    #[error("Ổ đĩa còn {0} quy tắc đặt tệp. Hãy xóa các quy tắc trước.")]
    HasPlacementRules(i64),
    #[error("Không thể đổi loại ổ đĩa hoặc mount_path khi đã có tệp.")]
    DriverOrMountPathLocked,
    #[error("{0}")]
    InvalidConfig(String),
    #[error("Không mã hóa hoặc giải mã được khóa bí mật của ổ đĩa.")]
    Secret,
    #[error("Không thể vô hiệu hóa ổ đĩa còn {0} tệp. Hãy chuyển tệp sang ổ khác trước.")]
    DisableHasFiles(i64),
    #[error("{}", messages::disk_has_thumbnails(*.0))]
    HasThumbnails(i64),
    #[error("{}", messages::disk_not_found())]
    NotFound,
    #[error("{0}")]
    Database(laravel::Error),
}

impl From<laravel::Error> for DiskError {
    fn from(err: laravel::Error) -> Self {
        Self::Database(err)
    }
}

/// Gia tri bi mat da ma hoa (ciphertext) luu trong `config`. `Debug` luon che.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalDiskConfig {
    #[serde(default)]
    pub mount_path: String,
}

/// Dang ghi trong `storage_disks.config` cho driver `s3`. Ban seed mac dinh
/// (`credentials_from_env: true`) khong co khoa; khoa doc tu `AWS_*`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct S3DiskConfig {
    pub bucket: String,
    #[serde(default = "default_region")]
    pub region: String,
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub path_style: bool,
    #[serde(default)]
    pub public_url: Option<String>,
    #[serde(default)]
    pub access_key: Option<String>,
    #[serde(default)]
    pub secret_key_encrypted: Option<Secret>,
    #[serde(default)]
    pub credentials_from_env: bool,
}

fn default_region() -> String {
    "us-east-1".to_string()
}

impl S3DiskConfig {
    /// Dat khoa bi mat tu ban ro; chi ciphertext duoc giu lai.
    pub fn set_secret_key(&mut self, plain: &str) -> Result<(), DiskError> {
        self.secret_key_encrypted = Some(encrypt_secret(plain)?);
        Ok(())
    }

    #[doc(hidden)]
    pub fn credentials(
        &self,
        decrypt: impl Fn(&Secret) -> Result<String, DiskError>,
    ) -> Result<Option<(String, String)>, DiskError> {
        if self.credentials_from_env {
            return Ok(env_credentials());
        }
        match (&self.access_key, &self.secret_key_encrypted) {
            (Some(access), Some(secret)) => Ok(Some((access.clone(), decrypt(secret)?))),
            _ => Ok(None),
        }
    }

    fn to_s3_disk(&self, decrypt: impl Fn(&Secret) -> Result<String, DiskError>) -> Result<S3Disk, DiskError> {
        let mut disk = S3Disk::new(self.bucket.clone(), self.region.clone());
        if let Some(endpoint) = self.endpoint.as_ref().filter(|e| !e.is_empty()) {
            disk = disk.endpoint(endpoint.clone());
        }
        if self.path_style {
            disk = disk.path_style();
        }
        if let Some(url) = self.public_url.as_ref().filter(|u| !u.is_empty()) {
            disk = disk.public_url(url.clone());
        }
        if let Some((access, secret)) = self.credentials(decrypt)? {
            disk = disk.credentials(access, secret);
        }
        Ok(disk)
    }
}

/// Doc `AWS_*` tu process env, roi tu cau hinh disk `s3` cua framework
/// (cau hinh nay doc ca `.env`).
fn env_credentials() -> Option<(String, String)> {
    if let (Ok(access), Ok(secret)) = (
        std::env::var("AWS_ACCESS_KEY_ID"),
        std::env::var("AWS_SECRET_ACCESS_KEY"),
    ) && !access.is_empty()
        && !secret.is_empty()
    {
        return Some((access, secret));
    }
    let config = laravel::config();
    match config.section::<Filesystems>().disks.get("s3") {
        Some(FrameworkDiskConfig::S3(disk)) => disk
            .credentials
            .as_ref()
            .map(|c| (c.access_key.clone(), c.secret_key.clone())),
        _ => None,
    }
}

/// Drivers of remote disks: the server proxies them through a local cache disk (`remote_disk`).
pub const REMOTE_DRIVERS: [&str; 3] = ["sftp", "ftp", "webdav"];
/// `storage_disks.role`: a disk that holds files, or a local disk that caches remote disks.
pub const ROLE_STORAGE: &str = "storage";
pub const ROLE_CACHE: &str = "cache";

pub fn is_remote_driver(driver: &str) -> bool {
    REMOTE_DRIVERS.contains(&driver)
}

/// Dang ghi trong `storage_disks.config` cho driver `sftp`. Mat khau luu o dang ma hoa;
/// khoa rieng la duong dan tep tren may chu LaraNAS (khong nam trong DB).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SftpDiskConfig {
    pub host: String,
    #[serde(default = "default_sftp_port")]
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub password_encrypted: Option<Secret>,
    #[serde(default)]
    pub key_path: Option<String>,
    /// Thu muc goc tren may chu SFTP; rong = thu muc mac dinh cua tai khoan.
    #[serde(default)]
    pub root: String,
    /// `strict` | `add` (tin khoa lan dau) | `accept` (khong kiem tra khoa may chu).
    #[serde(default = "default_known_hosts")]
    pub known_hosts: String,
}

fn default_sftp_port() -> u16 {
    22
}

fn default_known_hosts() -> String {
    "add".to_string()
}

/// Dang ghi trong `storage_disks.config` cho driver `webdav`. Khong co `username` = an danh;
/// mat khau luu o dang ma hoa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebdavDiskConfig {
    /// `http(s)://host[:port]`, co the kem duong dan.
    pub endpoint: String,
    /// Thu muc goc tren may chu (vd `/remote.php/dav/files/ten`); rong = goc cua `endpoint`.
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password_encrypted: Option<Secret>,
    #[serde(default = "default_webdav_timeout")]
    pub timeout_secs: u64,
    /// `1.2` | `1.3`: chi dung dung phien ban nay; `None` = tu chon (1.2 tro len).
    #[serde(default)]
    pub tls_version: Option<String>,
    /// `http(s)://may-chu[:cong]` cua proxy HTTP, khong kem tai khoan.
    #[serde(default)]
    pub proxy: Option<String>,
    /// Van tay SHA-256 (64 ky tu hex thuong) cua chung chi duy nhat duoc tin; `None` = kiem tra nhu binh thuong.
    #[serde(default)]
    pub cert_sha256: Option<String>,
}

fn default_webdav_timeout() -> u64 {
    webdav_disk::DEFAULT_TIMEOUT_SECS
}

/// Dang ghi trong `storage_disks.config` cho driver `ftp`. Khong co `username` = an danh;
/// mat khau luu o dang ma hoa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FtpDiskConfig {
    pub host: String,
    #[serde(default = "default_ftp_port")]
    pub port: u16,
    /// `true` = FTPS (explicit TLS); `false` gui mat khau va du lieu khong ma hoa.
    #[serde(default = "default_ftp_tls")]
    pub tls: bool,
    /// Thu muc goc tren may chu; rong = goc cua may chu FTP (khong phai thu muc tai khoan).
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password_encrypted: Option<Secret>,
    #[serde(default = "default_ftp_timeout")]
    pub timeout_secs: u64,
}

fn default_ftp_port() -> u16 {
    ftp_disk::DEFAULT_PORT
}

fn default_ftp_tls() -> bool {
    true
}

fn default_ftp_timeout() -> u64 {
    ftp_disk::DEFAULT_TIMEOUT_SECS
}

pub const KNOWN_HOSTS_STRATEGIES: [&str; 3] = ["strict", "add", "accept"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiskConfig {
    Local(LocalDiskConfig),
    S3(S3DiskConfig),
    Sftp(SftpDiskConfig),
    Webdav(WebdavDiskConfig),
    Ftp(FtpDiskConfig),
}

impl DiskConfig {
    /// Doc `config` JSON theo cot `driver` (ca ban seed lan ban tao qua API).
    pub fn from_json(driver: &str, config: &Value) -> Result<Self, DiskError> {
        let invalid = |e: serde_json::Error| DiskError::InvalidConfig(format!("Cấu hình ổ đĩa không hợp lệ: {e}"));
        match driver {
            "local" => serde_json::from_value(config.clone()).map(Self::Local).map_err(invalid),
            "s3" => serde_json::from_value(config.clone()).map(Self::S3).map_err(invalid),
            "sftp" => serde_json::from_value(config.clone()).map(Self::Sftp).map_err(invalid),
            "webdav" => serde_json::from_value(config.clone())
                .map(Self::Webdav)
                .map_err(invalid),
            "ftp" => serde_json::from_value(config.clone()).map(Self::Ftp).map_err(invalid),
            other => Err(DiskError::InvalidConfig(format!(
                "Loại ổ đĩa không được hỗ trợ: {other}"
            ))),
        }
    }

    /// JSON ghi vao DB (co ciphertext cua secret neu co).
    pub fn to_json(&self) -> Value {
        match self {
            Self::Local(c) => serde_json::to_value(c),
            Self::S3(c) => serde_json::to_value(c),
            Self::Sftp(c) => serde_json::to_value(c),
            Self::Webdav(c) => serde_json::to_value(c),
            Self::Ftp(c) => serde_json::to_value(c),
        }
        .unwrap_or(Value::Null)
    }

    pub fn is_remote(&self) -> bool {
        is_remote_driver(self.driver())
    }

    /// JSON tra ve cho API/log: khong co secret, chi bao `has_secret`.
    pub fn to_public_json(&self) -> Value {
        match self {
            Self::Local(c) => json!({ "mount_path": c.mount_path }),
            Self::S3(c) => json!({
                "bucket": c.bucket,
                "region": c.region,
                "endpoint": c.endpoint,
                "path_style": c.path_style,
                "public_url": c.public_url,
                "access_key": c.access_key,
                "has_secret": c.secret_key_encrypted.is_some(),
                "credentials_from_env": c.credentials_from_env,
            }),
            Self::Sftp(c) => json!({
                "host": c.host,
                "port": c.port,
                "username": c.username,
                "has_password": c.password_encrypted.is_some(),
                "key_path": c.key_path,
                "root": c.root,
                "known_hosts": c.known_hosts,
            }),
            Self::Webdav(c) => json!({
                "endpoint": c.endpoint,
                "root": c.root,
                "username": c.username,
                "has_password": c.password_encrypted.is_some(),
                "timeout_secs": c.timeout_secs,
                "tls_version": c.tls_version,
                "cert_sha256": c.cert_sha256,
                "proxy": c.proxy,
            }),
            Self::Ftp(c) => json!({
                "host": c.host,
                "port": c.port,
                "tls": c.tls,
                "root": c.root,
                "username": c.username,
                "has_password": c.password_encrypted.is_some(),
                "timeout_secs": c.timeout_secs,
            }),
        }
    }

    pub fn driver(&self) -> &'static str {
        match self {
            Self::Local(_) => "local",
            Self::S3(_) => "s3",
            Self::Sftp(_) => "sftp",
            Self::Webdav(_) => "webdav",
            Self::Ftp(_) => "ftp",
        }
    }
}

#[doc(hidden)]
pub fn seal(encrypter: &Encrypter, plain: &str) -> Result<Secret, DiskError> {
    encrypter
        .encrypt_string(plain)
        .map(Secret)
        .map_err(|_| DiskError::Secret)
}

#[doc(hidden)]
pub fn open(encrypter: &Encrypter, secret: &Secret) -> Result<String, DiskError> {
    encrypter.decrypt_string(&secret.0).map_err(|_| DiskError::Secret)
}

/// Ma hoa bang encrypter cua framework (khoa tu `APP_KEY`; giai ma thu ca `APP_PREVIOUS_KEYS`).
pub fn encrypt_secret(plain: &str) -> Result<Secret, DiskError> {
    seal(&app_encrypter()?, plain)
}

pub fn decrypt_secret(secret: &Secret) -> Result<String, DiskError> {
    open(&app_encrypter()?, secret)
}

fn app_encrypter() -> Result<Encrypter, DiskError> {
    let config = laravel::config();
    Encrypter::from_config(config.section::<App>()).map_err(|_| DiskError::Secret)
}

/// Kiem tra `mount_path` theo `DISKS_MAX_LOCAL_MOUNT_ROOT` (neu dat).
pub fn validate_mount_path(path: &Path) -> Result<(), DiskError> {
    let root = std::env::var_os(MAX_LOCAL_MOUNT_ROOT_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    validate_mount_path_in(path, root.as_deref())
}

/// Ton tai, la thu muc, ghi duoc, khong co `..`, va (sau canonicalize, tuc da
/// giai symlink) nam duoi `root`.
pub fn validate_mount_path_in(path: &Path, root: Option<&Path>) -> Result<(), DiskError> {
    let bad = |msg: &str| DiskError::InvalidMountPath(msg.to_string());

    if path.as_os_str().is_empty() {
        return Err(bad("Đường dẫn gắn kết không được để trống."));
    }
    if path.components().any(|c| c == Component::ParentDir) {
        return Err(bad("Đường dẫn gắn kết không được chứa \"..\"."));
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| bad("Đường dẫn gắn kết không tồn tại."))?;
    if !canonical.is_dir() {
        return Err(bad("Đường dẫn gắn kết phải là thư mục."));
    }
    if let Some(root) = root {
        let root = root
            .canonicalize()
            .map_err(|_| bad("Thư mục gốc cho phép gắn kết không hợp lệ."))?;
        if !canonical.starts_with(&root) {
            return Err(bad("Đường dẫn gắn kết nằm ngoài thư mục gốc cho phép."));
        }
    }
    check_writable(&canonical)
}

fn check_writable(dir: &Path) -> Result<(), DiskError> {
    let probe = dir.join(format!(".laranas-write-probe-{}", uuid::Uuid::new_v4()));
    let not_writable = || DiskError::InvalidMountPath("Thư mục gắn kết không ghi được.".to_string());
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|_| not_writable())?;
    std::fs::remove_file(&probe).map_err(|_| not_writable())
}

/// Ghi roi xoa mot object thu tren bucket (Req 1.5, 1.7).
pub async fn probe_s3(config: &S3DiskConfig) -> Result<(), DiskError> {
    let failed = |e: laravel::Error| DiskError::ConnectionFailed(format!("Không kết nối được S3: {e}"));
    let disk = storage::build(config.to_s3_disk(decrypt_secret)?).map_err(failed)?;
    let key = format!(".laranas-probe/{}", uuid::Uuid::new_v4());
    disk.put(&key, "laranas-probe").await.map_err(failed)?;
    disk.delete(&key).await.map_err(failed)
}

/// O tu xa: o cache phai san sang, roi ghi, doc va xoa mot tep thu truc tiep tren may chu.
async fn probe_remote(config: &DiskConfig) -> Result<(), DiskError> {
    remote_disk::cache_disk()
        .await
        .map_err(|err| DiskError::InvalidConfig(err.to_string()))?;
    let operator = remote_disk::operator(config)?;
    remote_disk::probe_operator(&operator, Some(config))
        .await
        .map_err(DiskError::ConnectionFailed)
}

/// Build disk framework cho mot `Storage_Disk`.
pub fn framework_disk(disk: &StorageDisk) -> laravel::Result<Disk> {
    let config = DiskConfig::from_json(&disk.driver, &disk.config)?;
    storage::build(framework_config(&config)?)
}

fn framework_config(config: &DiskConfig) -> Result<FrameworkDiskConfig, DiskError> {
    match config {
        DiskConfig::Local(local) => {
            if local.mount_path.is_empty() {
                return Err(DiskError::InvalidConfig("Ổ đĩa local chưa có mount_path.".to_string()));
            }
            Ok(LocalDisk::new(&local.mount_path).into())
        }
        DiskConfig::S3(s3) => Ok(s3.to_s3_disk(decrypt_secret)?.into()),
        DiskConfig::Sftp(_) | DiskConfig::Webdav(_) | DiskConfig::Ftp(_) => Err(DiskError::InvalidConfig(
            "Ổ từ xa không có disk framework; dùng `open_disk`.".to_string(),
        )),
    }
}

/// Mo disk de doc/ghi: Local/S3 qua framework, o tu xa qua cache local (`remote_disk`).
pub async fn open_disk(disk: &StorageDisk) -> Result<DiskHandle, StorageError> {
    if is_remote_driver(&disk.driver) {
        return Ok(DiskHandle::Remote(Arc::new(Box::pin(remote_disk::open(disk)).await?)));
    }
    Ok(DiskHandle::Framework(framework_disk(disk)?))
}

/// Dau vao tao disk. `config` S3 phai mang secret da ma hoa (`set_secret_key`).
#[derive(Debug, Clone)]
pub struct CreateDiskInput {
    pub name: String,
    pub read_only: bool,
    pub config: DiskConfig,
}
/// Phan phu cua mot disk lay tu nguon he thong (`disk_sources`): gioi han
/// upload, loai nguon va tham so API dung luong (token da ma hoa).
#[derive(Debug, Clone, Default)]
pub struct DiskExtras {
    pub quota_bytes: Option<u64>,
    pub provider: Option<String>,
    pub provider_config: Option<Value>,
    /// `Some(ROLE_CACHE)` danh dau o local lam cache cho o tu xa; `None` = `storage`.
    pub role: Option<String>,
    /// WebDAV: ghi nho chung chi chua duoc tin cua may chu ngay luc tao o.
    pub trust_first_certificate: bool,
}

/// Dau vao sua disk. `driver` / `mount_path` chi de phat hien yeu cau doi
/// khi disk da co file (`DriverOrMountPathLocked`); khong bao gio duoc ghi.
#[derive(Debug, Clone, Default)]
pub struct UpdateDiskInput {
    pub name: Option<String>,
    pub is_enabled: Option<bool>,
    pub read_only: Option<bool>,
    pub driver: Option<String>,
    pub mount_path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DiskSummary {
    pub disk: StorageDisk,
    pub usage: DiskUsage,
    /// Dung luong LaraNAS dang luu tren disk (so voi `quota_bytes`).
    pub stored_bytes: u64,
}

impl DiskSummary {
    /// `include_config = false` cho Manager (Req 1.3). `config` luon qua
    /// `to_public_json`, nen khong bao gio co secret.
    pub fn to_json(&self, include_config: bool) -> Value {
        let mut value = disk_to_json(&self.disk, include_config);
        value["usage"] = serde_json::to_value(self.usage).unwrap_or(Value::Null);
        value["stored_bytes"] = json!(self.stored_bytes);
        value
    }
}

/// JSON cong khai cua mot disk (khong co `secret_key`).
pub fn disk_to_json(disk: &StorageDisk, include_config: bool) -> Value {
    let mut value = json!({
        "id": disk.id,
        "name": disk.name,
        "driver": disk.driver,
        "is_default": disk.is_default,
        "is_enabled": disk.is_enabled,
        "read_only": disk.read_only,
        "tier": disk.tier,
        "quota_bytes": disk.quota_bytes,
        "provider": disk.provider,
        "role": disk.role,
        "health": {
            "status": disk.health_status,
            "message": disk.health_message,
            "checked_at": disk.health_checked_at,
        },
    });
    if include_config {
        value["config"] = DiskConfig::from_json(&disk.driver, &disk.config)
            .map(|c| c.to_public_json())
            .unwrap_or(Value::Null);
    }
    value
}

pub struct DiskRegistry;

impl DiskRegistry {
    pub async fn find(id: u64) -> Result<StorageDisk, DiskError> {
        StorageDisk::find(id).await?.ok_or(DiskError::NotFound)
    }

    pub async fn list_with_usage() -> laravel::Result<Vec<DiskSummary>> {
        let ids = db::query!("SELECT id FROM storage_disks ORDER BY id")
            .select()
            .await?
            .iter()
            .map(|row| row.try_get::<u64>("id"))
            .collect::<Result<Vec<_>, _>>()?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(disk) = StorageDisk::find(id).await? else {
                continue;
            };
            let usage = match disk_usage::usage(&disk).await {
                Ok(usage) => usage,
                Err(err) => {
                    tracing::warn!(error = %err, disk_id = disk.id, "disk usage unavailable");
                    DiskUsage {
                        total: None,
                        free: None,
                        used: 0,
                        files_count: u64::try_from(file_count(&disk).await?).unwrap_or(0),
                    }
                }
            };
            let stored_bytes = disk_usage::stored_bytes(&disk).await.unwrap_or(0);
            out.push(DiskSummary {
                disk,
                usage,
                stored_bytes,
            });
        }
        Ok(out)
    }

    /// Chi dang ky disk; khong quet tep co san trong `mount_path` (Req 6.6).
    pub async fn create(input: CreateDiskInput) -> Result<StorageDisk, DiskError> {
        Self::create_with(input, DiskExtras::default()).await
    }
    pub async fn create_with(mut input: CreateDiskInput, extras: DiskExtras) -> Result<StorageDisk, DiskError> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(DiskError::InvalidConfig(messages::disk_name_required()));
        }
        if extras.trust_first_certificate
            && let DiskConfig::Webdav(webdav) = &mut input.config
        {
            webdav_disk::validate_endpoint(&webdav.endpoint)?;
            webdav_disk::pin_first_certificate(webdav).await;
        }
        match &input.config {
            DiskConfig::Local(local) => validate_mount_path(Path::new(&local.mount_path))?,
            DiskConfig::S3(s3) => {
                if s3.bucket.trim().is_empty() {
                    return Err(DiskError::InvalidConfig(messages::disk_config_incomplete("bucket")));
                }
                probe_s3(s3).await?;
            }
            DiskConfig::Sftp(sftp) => {
                if sftp.host.trim().is_empty() || sftp.username.trim().is_empty() {
                    return Err(DiskError::InvalidConfig(messages::disk_config_incomplete(
                        "host / username",
                    )));
                }
                probe_remote(&input.config).await?;
            }
            DiskConfig::Webdav(webdav) => {
                webdav_disk::validate_endpoint(&webdav.endpoint)?;
                probe_remote(&input.config).await?;
            }
            DiskConfig::Ftp(ftp) => {
                ftp_disk::validate(&ftp.host, &ftp.root, ftp.username.as_deref(), None)?;
                probe_remote(&input.config).await?;
            }
        }
        let disk = create!(StorageDisk {
            name: name,
            driver: input.config.driver().to_string(),
            config: input.config.to_json(),
            is_default: false,
            is_enabled: true,
            read_only: input.read_only,
            health_status: "online".to_string(),
            health_message: None,
            health_checked_at: None,
            quota_bytes: extras.quota_bytes.map(|q| i64::try_from(q).unwrap_or(i64::MAX)),
            provider: extras.provider,
            provider_config: extras.provider_config,
            role: extras.role.unwrap_or_else(|| ROLE_STORAGE.to_string()),
        })
        .await?;
        Ok(disk)
    }

    /// Chi doi `name`, `is_enabled`, `read_only`; ghi activity log (Req 1.10).
    pub async fn update(actor_id: Option<u64>, id: u64, input: UpdateDiskInput) -> Result<StorageDisk, DiskError> {
        let disk = Self::find(id).await?;
        let files = file_count(&disk).await?;

        if files > 0 {
            let driver_changed = input.driver.as_deref().is_some_and(|d| d != disk.driver);
            let current_mount = match DiskConfig::from_json(&disk.driver, &disk.config) {
                Ok(DiskConfig::Local(local)) => Some(local.mount_path),
                _ => None,
            };
            let mount_changed = input
                .mount_path
                .as_deref()
                .is_some_and(|m| current_mount.as_deref() != Some(m));
            if driver_changed || mount_changed {
                return Err(DiskError::DriverOrMountPathLocked);
            }
            if input.is_enabled == Some(false) {
                return Err(DiskError::DisableHasFiles(files));
            }
        }
        if input.is_enabled == Some(false) {
            ensure_no_thumbnails(&disk).await?;
        }

        let name = match input.name.as_deref().map(str::trim) {
            Some("") => return Err(DiskError::InvalidConfig(messages::disk_name_required())),
            Some(name) => name.to_string(),
            None => disk.name.clone(),
        };
        let is_enabled = input.is_enabled.unwrap_or(disk.is_enabled);
        let read_only = input.read_only.unwrap_or(disk.read_only);
        let now: Timestamp = laravel::now().into();
        db::table("storage_disks")
            .filter(col("id").eq(id))
            .update(values! { name: name.clone(), is_enabled: is_enabled, read_only: read_only, updated_at: now })
            .await?;

        ActivityLogService::record_subject(
            actor_id,
            ACTION_UPDATED,
            SUBJECT_TYPE_STORAGE_DISK,
            id,
            Some(json!({
                "old": { "name": disk.name, "is_enabled": disk.is_enabled, "read_only": disk.read_only },
                "new": { "name": name, "is_enabled": is_enabled, "read_only": read_only },
            })),
        )
        .await;
        Self::find(id).await
    }

    /// Dat hoac go gioi han dung luong LaraNAS duoc luu len disk (`None` = khong gioi han).
    pub async fn set_quota(actor_id: Option<u64>, id: u64, quota_bytes: Option<u64>) -> Result<StorageDisk, DiskError> {
        let disk = Self::find(id).await?;
        let value = quota_bytes.map(|q| i64::try_from(q).unwrap_or(i64::MAX));
        let now: Timestamp = laravel::now().into();
        db::table("storage_disks")
            .filter(col("id").eq(id))
            .update(values! { quota_bytes: value, updated_at: now })
            .await?;
        ActivityLogService::record_subject(
            actor_id,
            ACTION_UPDATED,
            SUBJECT_TYPE_STORAGE_DISK,
            id,
            Some(json!({ "old": { "quota_bytes": disk.quota_bytes }, "new": { "quota_bytes": value } })),
        )
        .await;
        disk_usage::invalidate(id);
        Self::find(id).await
    }
    /// Dat tang luu tru (`hot` | `cold`, P6). Chunk chi chuyen sang disk
    /// `cold` khong phai Default_Disk (`ChunkTiering`).
    pub async fn set_tier(actor_id: Option<u64>, id: u64, tier: &str) -> Result<StorageDisk, DiskError> {
        if ![TIER_HOT, TIER_COLD].contains(&tier) {
            return Err(DiskError::InvalidConfig(messages::disk_tier_invalid()));
        }
        let disk = Self::find(id).await?;
        let now: Timestamp = laravel::now().into();
        db::table("storage_disks")
            .filter(col("id").eq(id))
            .update(values! { tier: tier.to_string(), updated_at: now })
            .await?;
        ActivityLogService::record_subject(
            actor_id,
            ACTION_UPDATED,
            SUBJECT_TYPE_STORAGE_DISK,
            id,
            Some(json!({ "old": { "tier": disk.tier }, "new": { "tier": tier } })),
        )
        .await;
        Self::find(id).await
    }

    /// Chi xoa dong DB; tep vat ly tren mount_path/bucket khong bi dong den (Req 6.3).
    pub async fn delete(id: u64) -> Result<(), DiskError> {
        let disk = Self::find(id).await?;
        if disk.is_default {
            return Err(DiskError::IsDefault);
        }
        let files = file_count(&disk).await?;
        if files > 0 || version_count(&disk).await? > 0 || blob_count(&disk).await? > 0 {
            return Err(DiskError::HasFiles(files));
        }
        ensure_no_thumbnails(&disk).await?;
        // `placement_rules.disk_id` khong co ON DELETE: xoa luc con rule se loi FK.
        let rules = db::query!("SELECT COUNT(*) FROM placement_rules WHERE disk_id = {id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        if rules > 0 {
            return Err(DiskError::HasPlacementRules(rules));
        }
        db::query!("DELETE FROM storage_disks WHERE id = {id}").update().await?;
        disk_usage::invalidate(id);
        Ok(())
    }

    /// Doi co mac dinh trong mot giao dich: luon co dung mot disk mac dinh.
    /// O tu xa khong lam mac dinh duoc: thumbnail va preview luon doc tu `FILESYSTEM_DISK`.
    pub async fn set_default(id: u64) -> Result<(), DiskError> {
        let disk = Self::find(id).await?;
        if is_remote_driver(&disk.driver) {
            return Err(DiskError::InvalidConfig(
                "Ổ từ xa không thể làm ổ đĩa mặc định.".to_string(),
            ));
        }
        db::transaction(async |_tx| {
            let now: Timestamp = laravel::now().into();
            db::table("storage_disks")
                .filter(col("is_default").eq(true))
                .update(values! { is_default: false, updated_at: now })
                .await?;
            db::table("storage_disks")
                .filter(col("id").eq(id))
                .update(values! { is_default: true, updated_at: now })
                .await?;
            Ok(())
        })
        .await?;
        Ok(())
    }
}

/// Ten disk framework cua mot Storage_Disk.
pub fn framework_disk_name(id: u64) -> String {
    format!("disk_{id}")
}

/// Cac disk framework `disk_<id>` da nap luc khoi dong (chi disk dang bat).
/// `StorageManager` cua framework giu ban sao `Filesystems` co dinh tu luc
/// dang ky, nen `add_disk` chi dung duoc truoc do. Vi vay manager rieng nay
/// duoc dung tu `Filesystems` cua app cong them cac disk dong; disk goc
/// (`local`, `public`, `s3`) va manager cua framework khong doi.
#[derive(Default)]
pub struct FrameworkDisks {
    loaded: RwLock<Option<Loaded>>,
}

struct Loaded {
    manager: Arc<StorageManager>,
    names: Vec<String>,
}

impl FrameworkDisks {
    /// Ten `disk_<id>` dang duoc dang ky (da sap xep).
    pub fn names(&self) -> Vec<String> {
        let guard = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        guard.as_ref().map(|l| l.names.clone()).unwrap_or_default()
    }

    /// Manager gom disk goc va `disk_<id>`; `None` truoc khi nap.
    pub fn manager(&self) -> Option<Arc<StorageManager>> {
        let guard = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        guard.as_ref().map(|l| Arc::clone(&l.manager))
    }

    /// Doc lai Storage_Disk dang bat tu DB va dang ky tung disk bang
    /// `Filesystems::add_disk`. Disk co cau hinh loi bi bo qua (co log).
    pub async fn reload(&self) -> laravel::Result<()> {
        let yes = true;
        let ids = db::query!("SELECT id FROM storage_disks WHERE is_enabled = {yes} ORDER BY id")
            .select()
            .await?
            .iter()
            .map(|row| row.try_get::<u64>("id"))
            .collect::<Result<Vec<_>, _>>()?;

        let config = laravel::config();
        let mut filesystems = config.section::<Filesystems>().clone();
        let mut names = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(disk) = StorageDisk::find(id).await? else {
                continue;
            };
            match DiskConfig::from_json(&disk.driver, &disk.config).and_then(|c| framework_config(&c)) {
                Ok(disk_config) => {
                    let name = framework_disk_name(id);
                    filesystems.add_disk(name.clone(), disk_config);
                    names.push(name);
                }
                Err(err) => tracing::warn!(error = %err, disk_id = id, "storage disk skipped at boot"),
            }
        }

        let manager = Arc::new(StorageManager::new(&filesystems, &config.section::<App>().base_path));
        *self.loaded.write().unwrap_or_else(PoisonError::into_inner) = Some(Loaded { manager, names });
        Ok(())
    }
}

/// Dong Default_Disk lech voi `FILESYSTEM_DISK` hien tai (vd seed luc con
/// `local`, sau doi `.env` sang `s3`) thi cap nhat driver/config cho khop. File
/// cua Default_Disk luon doc/ghi qua disk mac dinh cua framework, nen dong DB
/// chi mo ta lai dung disk dang dung. Ten chi doi khi van la ten seed cu (bang
/// ten driver); ten admin tu dat duoc giu. Tra ve id khi co cap nhat.
pub async fn sync_default_disk() -> laravel::Result<Option<u64>> {
    let Some(disk) = StorageDisk::query()
        .filter(StorageDisk::is_default.eq(true))
        .order_by(StorageDisk::id)
        .first()
        .await?
    else {
        return Ok(None);
    };
    let (name, driver, config) = configured_default();
    if disk.driver == driver && disk.config == config {
        return Ok(None);
    }
    let name = if disk.name == disk.driver {
        name
    } else {
        disk.name.clone()
    };
    let now: Timestamp = laravel::now().into();
    db::table("storage_disks")
        .filter(col("id").eq(disk.id))
        .update(values! { name: name, driver: driver, config: config, updated_at: now })
        .await?;
    disk_usage::invalidate(disk.id);
    Ok(Some(disk.id))
}

/// Khoi dong: tao Default_Disk neu DB chua co disk nao, roi nap cac disk dang
/// bat. DB chua migrate hoac loi khac chi ghi canh bao, khong lam hong boot.
pub async fn boot_disks(container: Container) {
    let result = async {
        ensure_default_disk().await?;
        if let Some(id) = sync_default_disk().await? {
            tracing::info!(disk_id = id, "default storage disk updated to match FILESYSTEM_DISK");
        }
        container.resolve::<FrameworkDisks>().await?.reload().await
    }
    .await;
    if let Err(err) = result {
        tracing::warn!(error = %err, "storage disks not loaded at boot; if a migration is pending, run `cargo run -- migrate`");
    }
}
/// Tien to doi tuong ung dung ghi len disk (xem `services::storage`).
const FILES_PREFIX: &str = "files/";
/// Tien to he thong (health/probe), khong bao gio la orphan disk.
const SYSTEM_PREFIXES: [&str; 2] = [".laranas-health/", ".laranas-probe/"];

/// Dong `files` ma doi tuong tren disk bi mat (orphan DB).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrphanDbEntry {
    pub id: u64,
    pub path: String,
}

/// Ket qua `rescan`: chi doc, khong thay doi du lieu.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RescanReport {
    /// Dong `files` khong co doi tuong tren disk.
    pub orphan_db: Vec<OrphanDbEntry>,
    /// Doi tuong tren disk (duoi `files/`) khong co dong `files` / `file_versions`.
    pub orphan_disk: Vec<String>,
}

fn is_system_path(path: &str) -> bool {
    SYSTEM_PREFIXES.iter().any(|p| path.starts_with(p))
}

impl DiskRegistry {
    /// So khop `files.path` cua disk (`disk_id = id`, them `NULL` neu la
    /// Default_Disk) voi cac doi tuong duoi `files/` tren disk. Phien ban
    /// (`file_versions.storage_path`) cua cac file do duoc tinh la co dong.
    /// Khong ghi DB, khong xoa doi tuong.
    pub async fn rescan(id: u64) -> Result<RescanReport, DiskError> {
        use laravel::stream::TryStreamExt;
        use std::collections::BTreeSet;

        let disk = Self::find(id).await?;
        let framework = open_disk(&disk)
            .await
            .map_err(|err| DiskError::ConnectionFailed(err.to_string()))?;

        let mut on_disk = BTreeSet::new();
        let mut listing = framework.all_files(FILES_PREFIX.trim_end_matches('/'));
        while let Some(path) = listing.try_next().await? {
            if path.starts_with(FILES_PREFIX) && !path.ends_with('/') && !is_system_path(&path) {
                on_disk.insert(path);
            }
        }

        let (rows, versions) = if disk.is_default {
            (
                db::query!("SELECT id, path FROM files WHERE path IS NOT NULL AND (disk_id = {id} OR disk_id IS NULL)")
                    .select()
                    .await?,
                db::query!(
                    "SELECT v.storage_path AS path FROM file_versions v JOIN files f ON f.id = v.file_id \
                     WHERE v.storage_path IS NOT NULL AND (f.disk_id = {id} OR f.disk_id IS NULL)"
                )
                .select()
                .await?,
            )
        } else {
            (
                db::query!("SELECT id, path FROM files WHERE path IS NOT NULL AND disk_id = {id}")
                    .select()
                    .await?,
                db::query!(
                    "SELECT v.storage_path AS path FROM file_versions v JOIN files f ON f.id = v.file_id \
                     WHERE v.storage_path IS NOT NULL AND f.disk_id = {id}"
                )
                .select()
                .await?,
            )
        };

        let mut known = BTreeSet::new();
        let mut orphan_db = Vec::new();
        for row in &rows {
            let file_id = row.try_get::<u64>("id")?;
            let path = row.try_get::<String>("path")?;
            let present = if path.starts_with(FILES_PREFIX) {
                on_disk.contains(&path)
            } else {
                framework.exists(&path).await?
            };
            if !present {
                orphan_db.push(OrphanDbEntry {
                    id: file_id,
                    path: path.clone(),
                });
            }
            known.insert(path);
        }
        for row in &versions {
            known.insert(row.try_get::<String>("path")?);
        }

        let orphan_disk = on_disk.into_iter().filter(|p| !known.contains(p)).collect();
        Ok(RescanReport { orphan_db, orphan_disk })
    }
}

async fn ensure_no_thumbnails(disk: &StorageDisk) -> Result<(), DiskError> {
    match media_disks::media_count(disk).await? {
        0 => Ok(()),
        count => Err(DiskError::HasThumbnails(count)),
    }
}

/// So file cua disk. `files.disk_id IS NULL` la Default_Disk.
async fn file_count(disk: &StorageDisk) -> laravel::Result<i64> {
    let id = disk.id;
    let count = if disk.is_default {
        db::query!("SELECT COUNT(*) FROM files WHERE disk_id = {id} OR disk_id IS NULL")
            .scalar::<i64>()
            .await?
    } else {
        db::query!("SELECT COUNT(*) FROM files WHERE disk_id = {id}")
            .scalar::<i64>()
            .await?
    };
    Ok(count.unwrap_or(0))
}

/// Chunk cua chunk store nam tren disk nay (Default_Disk khong xoa duoc nen
/// khong can tinh `disk_id IS NULL`).
async fn blob_count(disk: &StorageDisk) -> laravel::Result<i64> {
    let id = disk.id;
    let count = db::query!("SELECT COUNT(*) FROM blobs WHERE disk_id = {id}")
        .scalar::<i64>()
        .await?;
    Ok(count.unwrap_or(0))
}

/// `file_versions` khong co `disk_id`: phien ban nam tren disk cua file goc.
async fn version_count(disk: &StorageDisk) -> laravel::Result<i64> {
    let id = disk.id;
    let count = if disk.is_default {
        db::query!(
            "SELECT COUNT(*) FROM file_versions v JOIN files f ON f.id = v.file_id \
             WHERE f.disk_id = {id} OR f.disk_id IS NULL"
        )
        .scalar::<i64>()
        .await?
    } else {
        db::query!("SELECT COUNT(*) FROM file_versions v JOIN files f ON f.id = v.file_id WHERE f.disk_id = {id}")
            .scalar::<i64>()
            .await?
    };
    Ok(count.unwrap_or(0))
}
