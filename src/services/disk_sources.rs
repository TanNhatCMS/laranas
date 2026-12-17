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
    DiskConfig, DiskError, DiskExtras, LocalDiskConfig, S3DiskConfig, encrypt_secret,
};

/// Loai nguon da ho tro. WebDAV / SFTP / FTP can lop adapter rieng (chua co).
pub const KINDS: [&str; 7] = [
    "local",
    "amazon_s3",
    "s3_compatible",
    "r2",
    "idrive_e2",
    "minio",
    "rustfs",
];

/// Loai nam trong ke hoach nhung chua co lop ket noi (can adapter rieng).
pub const PLANNED_KINDS: [&str; 3] = ["webdav", "sftp", "ftp"];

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
        if self.kind == "local" { "local" } else { "s3" }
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
            "capacity_api": has_capacity_api(self),
        })
    }

    /// Cau hinh disk va phan phu (`provider`, API dung luong) tu nguon nay.
    pub fn to_disk(&self) -> Result<(DiskConfig, DiskExtras), DiskError> {
        let incomplete = |field: &str| DiskError::InvalidConfig(format!("Nguồn \"{}\" thiếu {field}.", self.key));
        let mut extras = DiskExtras {
            provider: Some(self.kind.clone()),
            ..DiskExtras::default()
        };
        if self.kind == "local" {
            let mount_path = clean(&self.mount_path).ok_or_else(|| incomplete("mount_path"))?;
            return Ok((DiskConfig::Local(LocalDiskConfig { mount_path }), extras));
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
