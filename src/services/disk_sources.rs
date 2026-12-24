//! Nguon o dia khai bao trong cau hinh he thong (`DISK_SOURCES`, `AWS_*`).
//!
//! Mot nguon chi la khuon mau: khong tu thanh Storage_Disk. Admin chon nguon
//! trong "Them o dia" (`DiskRegistry::create_with`), khoa bi mat khong bao gio
//! di qua giao dien hay API.
use laravel::config::filesystems::{DiskConfig as FrameworkDiskConfig, Filesystems};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::DiskSourcesConfig;
use crate::services::disk_registry::{
    DiskConfig, DiskError, DiskExtras, FtpDiskConfig, KNOWN_HOSTS_STRATEGIES, LocalDiskConfig, ROLE_CACHE,
    S3DiskConfig, SftpDiskConfig, WebdavDiskConfig, encrypt_secret,
};
use crate::services::{ftp_disk, webdav_disk};

/// Loai nguon da ho tro. `sftp`, `webdav` va `ftp` la o tu xa, doc/ghi qua o cache local (`remote_disk`).
pub const KINDS: [&str; 10] = [
    "local",
    "sftp",
    "webdav",
    "ftp",
    "amazon_s3",
    "s3_compatible",
    "r2",
    "idrive_e2",
    "minio",
    "rustfs",
];

/// Khoa cua nguon suy ra tu `AWS_*` (khong nam trong `DISK_SOURCES`).
pub const ENV_SOURCE_KEY: &str = "env";

#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    pub key: String,
    #[serde(default)]
    pub label: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub bucket: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub path_style: Option<bool>,
    #[serde(default)]
    pub public_url: Option<String>,
    #[serde(default)]
    pub access_key: Option<String>,
    #[serde(default)]
    pub secret_key: Option<String>,
    #[serde(default)]
    pub mount_path: Option<String>,
    /// R2: Account ID, dung de suy ra endpoint va doc dung luong.
    #[serde(default)]
    pub account_id: Option<String>,
    /// R2: API token co quyen doc Analytics (khong phai khoa S3).
    #[serde(default)]
    pub api_token: Option<String>,
    /// SFTP, FTP: may chu, cong (mac dinh 22, FTP 21), tai khoan va mat khau hoac duong dan khoa rieng (chi SFTP).
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub key_path: Option<String>,
    /// SFTP, WebDAV, FTP: thu muc goc tren may chu (rong = thu muc cua tai khoan / goc cua `endpoint` /
    /// goc cua may chu FTP).
    #[serde(default)]
    pub root: Option<String>,
    /// SFTP: `strict` | `add` (mac dinh) | `accept`.
    #[serde(default)]
    pub known_hosts: Option<String>,
    /// `cache`: o local lam bo nho dem cho o tu xa. Chi hop le voi `kind = local`.
    #[serde(default)]
    pub role: Option<String>,
    /// FTP: `true` (mac dinh) = FTPS, `false` = FTP khong ma hoa.
    #[serde(default)]
    pub tls: Option<bool>,
    /// WebDAV, FTP: so giay cho moi yeu cau (mac dinh 30).
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    /// WebDAV: `1.2` | `1.3`; bo trong = tu chon.
    #[serde(default)]
    pub tls_version: Option<String>,
    /// WebDAV: dia chi proxy HTTP, khong kem tai khoan.
    #[serde(default)]
    pub proxy: Option<String>,
    /// WebDAV: van tay SHA-256 cua chung chi tu ky duoc tin.
    #[serde(default)]
    pub cert_sha256: Option<String>,
    /// WebDAV: tu ghi nho chung chi tu ky ngay luc tao o (nhu `known_hosts = add` cua SFTP).
    #[serde(default)]
    pub trust_first_certificate: Option<bool>,
    #[serde(skip)]
    pub from_env: bool,
}

/// Dung `kind` cho phep doc dung luong that tu nha cung cap.
fn has_capacity_api(source: &Source) -> bool {
    match source.kind.as_str() {
        "minio" | "rustfs" => true,
        "r2" => source.account_id.is_some() && source.api_token.is_some(),
        _ => false,
    }
}

fn default_path_style(kind: &str) -> bool {
    matches!(kind, "r2" | "idrive_e2" | "minio" | "rustfs")
}

fn default_region(kind: &str) -> &'static str {
    if kind == "r2" { "auto" } else { "us-east-1" }
}

fn clean(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

impl Source {
    pub fn label(&self) -> String {
        clean(&self.label).unwrap_or_else(|| self.key.clone())
    }

    pub fn driver(&self) -> &'static str {
        match self.kind.as_str() {
            "local" => "local",
            "sftp" => "sftp",
            "webdav" => "webdav",
            "ftp" => "ftp",
            _ => "s3",
        }
    }

    fn endpoint(&self) -> Option<String> {
        clean(&self.endpoint).or_else(|| {
            (self.kind == "r2")
                .then(|| clean(&self.account_id))
                .flatten()
                .map(|account| format!("https://{account}.r2.cloudflarestorage.com"))
        })
    }

    /// JSON cong khai: khong co khoa bi mat, token hay mount_path nhay cam.
    pub fn to_public_json(&self) -> Value {
        json!({
            "key": self.key,
            "label": self.label(),
            "kind": self.kind,
            "driver": self.driver(),
            "endpoint": self.endpoint(),
            "bucket": clean(&self.bucket),
            "region": clean(&self.region).unwrap_or_else(|| default_region(&self.kind).to_string()),
            "path_style": self.path_style.unwrap_or_else(|| default_path_style(&self.kind)),
            "mount_path": clean(&self.mount_path),
            "host": clean(&self.host),
            "port": self.port,
            "username": clean(&self.username),
            "root": clean(&self.root),
            "role": clean(&self.role),
            "capacity_api": has_capacity_api(self),
        })
    }

    /// Cau hinh disk va phan phu (`provider`, API dung luong) tu nguon nay.
    pub fn to_disk(&self) -> Result<(DiskConfig, DiskExtras), DiskError> {
        let incomplete = |field: &str| DiskError::InvalidConfig(format!("Nguồn \"{}\" thiếu {field}.", self.key));
        let mut extras = DiskExtras {
            provider: Some(self.kind.clone()),
            trust_first_certificate: self.trust_first_certificate.unwrap_or(false),
            ..DiskExtras::default()
        };
        let role = clean(&self.role);
        if let Some(role) = &role
            && (role != ROLE_CACHE || self.kind != "local")
        {
            return Err(DiskError::InvalidConfig(format!(
                "Nguồn \"{}\": chỉ ổ local mới đặt được role \"{ROLE_CACHE}\".",
                self.key
            )));
        }
        extras.role = role;
        if self.kind == "local" {
            let mount_path = clean(&self.mount_path).ok_or_else(|| incomplete("mount_path"))?;
            return Ok((DiskConfig::Local(LocalDiskConfig { mount_path }), extras));
        }
        if self.kind == "sftp" {
            return Ok((DiskConfig::Sftp(self.to_sftp()?), extras));
        }
        if self.kind == "webdav" {
            return Ok((DiskConfig::Webdav(self.to_webdav()?), extras));
        }
        if self.kind == "ftp" {
            return Ok((DiskConfig::Ftp(self.to_ftp()?), extras));
        }
        let bucket = clean(&self.bucket).ok_or_else(|| incomplete("bucket"))?;
        let endpoint = self.endpoint();
        if self.kind != "amazon_s3" && endpoint.is_none() {
            return Err(incomplete("endpoint"));
        }
        let mut s3 = S3DiskConfig {
            bucket,
            region: clean(&self.region).unwrap_or_else(|| default_region(&self.kind).to_string()),
            endpoint,
            path_style: self.path_style.unwrap_or_else(|| default_path_style(&self.kind)),
            public_url: clean(&self.public_url),
            access_key: None,
            secret_key_encrypted: None,
            credentials_from_env: self.from_env,
        };
        if !self.from_env {
            let (Some(access), Some(secret)) = (clean(&self.access_key), clean(&self.secret_key)) else {
                return Err(incomplete("access_key / secret_key"));
            };
            s3.access_key = Some(access);
            s3.set_secret_key(&secret)?;
        }
        if self.kind == "r2"
            && let (Some(account), Some(token)) = (clean(&self.account_id), clean(&self.api_token))
        {
            extras.provider_config = Some(json!({
                "account_id": account,
                "api_token_encrypted": encrypt_secret(&token)?,
            }));
        }
        Ok((DiskConfig::S3(s3), extras))
    }

    /// SFTP config: host and username are required, plus a password or a key path (not both).
    /// The password is kept encrypted with `APP_KEY`; the key stays a file on the LaraNAS server.
    fn to_sftp(&self) -> Result<SftpDiskConfig, DiskError> {
        let incomplete = |field: &str| DiskError::InvalidConfig(format!("Nguồn \"{}\" thiếu {field}.", self.key));
        let host = clean(&self.host).ok_or_else(|| incomplete("host"))?;
        let username = clean(&self.username).ok_or_else(|| incomplete("username"))?;
        let key_path = clean(&self.key_path);
        let password = self.password.clone().filter(|p| !p.is_empty());
        if key_path.is_some() == password.is_some() {
            return Err(DiskError::InvalidConfig(format!(
                "Nguồn \"{}\" cần đúng một trong password hoặc key_path.",
                self.key
            )));
        }
        let known_hosts = clean(&self.known_hosts).unwrap_or_else(|| "add".to_string());
        if !KNOWN_HOSTS_STRATEGIES.contains(&known_hosts.as_str()) {
            return Err(DiskError::InvalidConfig(format!(
                "Nguồn \"{}\": known_hosts phải là strict, add hoặc accept.",
                self.key
            )));
        }
        Ok(SftpDiskConfig {
            host,
            port: self.port.filter(|p| *p > 0).unwrap_or(22),
            username,
            password_encrypted: password.as_deref().map(encrypt_secret).transpose()?,
            key_path,
            root: clean(&self.root).unwrap_or_default(),
            known_hosts,
        })
    }

    /// WebDAV config: the endpoint is required. No username and no password means anonymous access;
    /// a password alone is a mistake.
    fn to_webdav(&self) -> Result<WebdavDiskConfig, DiskError> {
        let incomplete = |field: &str| DiskError::InvalidConfig(format!("Nguồn \"{}\" thiếu {field}.", self.key));
        let endpoint = clean(&self.endpoint).ok_or_else(|| incomplete("endpoint"))?;
        webdav_disk::validate_endpoint(&endpoint)?;
        let username = clean(&self.username);
        let password = self.password.clone().filter(|p| !p.is_empty());
        if username.is_none() && password.is_some() {
            return Err(incomplete("username"));
        }
        let timeout_secs = self.timeout(webdav_disk::DEFAULT_TIMEOUT_SECS, webdav_disk::MAX_TIMEOUT_SECS)?;
        let tls_version = clean(&self.tls_version);
        if let Some(version) = &tls_version {
            webdav_disk::validate_tls_version(version)?;
        }
        let proxy = clean(&self.proxy);
        if let Some(proxy) = &proxy {
            webdav_disk::validate_proxy(proxy)?;
        }
        let cert_sha256 = clean(&self.cert_sha256)
            .map(|fingerprint| webdav_disk::validate_fingerprint(&fingerprint, &endpoint))
            .transpose()?;
        Ok(WebdavDiskConfig {
            endpoint,
            root: clean(&self.root).unwrap_or_default(),
            username,
            password_encrypted: password.as_deref().map(encrypt_secret).transpose()?,
            timeout_secs,
            tls_version,
            proxy,
            cert_sha256,
        })
    }

    /// FTP config: only the host is required. TLS is on unless it is turned off; the account follows
    /// the WebDAV rules.
    fn to_ftp(&self) -> Result<FtpDiskConfig, DiskError> {
        let incomplete = |field: &str| DiskError::InvalidConfig(format!("Nguồn \"{}\" thiếu {field}.", self.key));
        let host = clean(&self.host).ok_or_else(|| incomplete("host"))?;
        let root = clean(&self.root).unwrap_or_default();
        let username = clean(&self.username);
        let password = self.password.clone().filter(|p| !p.is_empty());
        if username.is_none() && password.is_some() {
            return Err(incomplete("username"));
        }
        ftp_disk::validate(&host, &root, username.as_deref(), password.as_deref())?;
        Ok(FtpDiskConfig {
            host,
            port: self.port.filter(|p| *p > 0).unwrap_or(ftp_disk::DEFAULT_PORT),
            tls: self.tls.unwrap_or(true),
            root,
            username,
            password_encrypted: password.as_deref().map(encrypt_secret).transpose()?,
            timeout_secs: self.timeout(ftp_disk::DEFAULT_TIMEOUT_SECS, ftp_disk::MAX_TIMEOUT_SECS)?,
        })
    }

    fn timeout(&self, default: u64, max: u64) -> Result<u64, DiskError> {
        let timeout_secs = self.timeout_secs.unwrap_or(default);
        if (1..=max).contains(&timeout_secs) {
            Ok(timeout_secs)
        } else {
            Err(DiskError::InvalidConfig(format!(
                "Nguồn \"{}\": thời gian chờ phải từ 1 đến {max} giây.",
                self.key
            )))
        }
    }
}

/// Nguon suy ra tu `AWS_*` / `FILESYSTEM_DISK=s3` neu bucket da duoc cau hinh.
fn env_source() -> Option<Source> {
    let config = laravel::config();
    let Some(FrameworkDiskConfig::S3(disk)) = config.section::<Filesystems>().disks.get("s3") else {
        return None;
    };
    if disk.bucket.trim().is_empty() {
        return None;
    }
    Some(Source {
        key: ENV_SOURCE_KEY.to_string(),
        label: Some("Cấu hình hệ thống (AWS_*)".to_string()),
        kind: (if disk.endpoint.is_some() {
            "s3_compatible"
        } else {
            "amazon_s3"
        })
        .to_string(),
        endpoint: disk.endpoint.clone(),
        bucket: Some(disk.bucket.clone()),
        region: Some(disk.region.clone()),
        path_style: Some(disk.path_style),
        public_url: disk.public_url.clone(),
        access_key: None,
        secret_key: None,
        mount_path: None,
        account_id: None,
        api_token: None,
        host: None,
        port: None,
        username: None,
        password: None,
        key_path: None,
        root: None,
        known_hosts: None,
        role: None,
        tls: None,
        timeout_secs: None,
        tls_version: None,
        cert_sha256: None,
        trust_first_certificate: None,
        proxy: None,
        from_env: true,
    })
}

/// Phan tich `DISK_SOURCES`; muc sai kieu hoac trung khoa bi bo qua (co log).
pub fn parse(raw: &str) -> Vec<Source> {
    let entries: Vec<Value> = match serde_json::from_str(raw) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!(%error, "DISK_SOURCES is not a valid JSON array");
            return Vec::new();
        }
    };
    let mut sources: Vec<Source> = Vec::new();
    for entry in entries {
        match serde_json::from_value::<Source>(entry) {
            Ok(source) if !KINDS.contains(&source.kind.as_str()) => {
                tracing::warn!(key = %source.key, kind = %source.kind, "disk source kind is not supported");
            }
            Ok(source) if source.key.trim().is_empty() || source.key == ENV_SOURCE_KEY => {
                tracing::warn!(key = %source.key, "disk source key is empty or reserved");
            }
            Ok(source) if sources.iter().any(|s| s.key == source.key) => {
                tracing::warn!(key = %source.key, "duplicate disk source key");
            }
            Ok(source) => sources.push(source),
            Err(error) => tracing::warn!(%error, "invalid disk source entry"),
        }
    }
    sources
}

pub fn all() -> Vec<Source> {
    let raw = laravel::config().section::<DiskSourcesConfig>().raw.clone();
    let mut sources = raw.as_deref().map(parse).unwrap_or_default();
    sources.extend(env_source());
    sources
}

pub fn find(key: &str) -> Option<Source> {
    all().into_iter().find(|source| source.key == key)
}
