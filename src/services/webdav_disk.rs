//! WebDAV side of a remote disk (`remote_disk` owns the cache and the sync queue).
//!
//! OpenDAL serves reads, listings and deletes. Uploads do not go through it: its WebDAV writer takes
//! the whole file as one buffer, so `put_file` streams the cache file from disk in a single PUT.
use std::path::Path;
use std::time::Duration;

use laravel::axum::http::{Method, Uri};
use laravel::http::client::{self, PendingRequest};
use opendal::Operator;
use opendal::layers::TimeoutLayer;
use opendal::raw::{build_rooted_absolute_path, normalize_root, percent_encode_path};
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::services::disk_capacity::ProviderSpace;
use crate::services::disk_registry::{DiskError, WebdavDiskConfig, decrypt_secret};

pub const DEFAULT_TIMEOUT_SECS: u64 = 30;
pub const MAX_TIMEOUT_SECS: u64 = 600;
/// Slowest upload that is still allowed to finish: a PUT gets extra time for its size.
const MIN_UPLOAD_BYTES_PER_SEC: u64 = 64 * 1024;
const QUOTA_TIMEOUT: Duration = Duration::from_secs(5);
const QUOTA_REQUEST: &str = r#"<?xml version="1.0" encoding="utf-8"?><D:propfind xmlns:D="DAV:"><D:prop><D:quota-available-bytes/><D:quota-used-bytes/></D:prop></D:propfind>"#;

/// `http(s)://host[:port][/path]`, without credentials or a query: the account has its own fields.
pub fn validate_endpoint(endpoint: &str) -> Result<(), DiskError> {
    let valid = endpoint.parse::<Uri>().is_ok_and(|uri| {
        matches!(uri.scheme_str(), Some("http" | "https"))
            && uri.host().is_some_and(|host| !host.is_empty())
            && uri
                .authority()
                .is_some_and(|authority| !authority.as_str().contains('@'))
            && uri.query().is_none()
    });
    if valid && !endpoint.contains('#') {
        Ok(())
    } else {
        Err(DiskError::InvalidConfig(
            "Địa chỉ WebDAV phải có dạng http(s)://máy-chủ[:cổng], không kèm tài khoản hay tham số.".to_string(),
        ))
    }
}

pub fn operator(config: &WebdavDiskConfig) -> Result<Operator, DiskError> {
    let mut builder = opendal::services::Webdav::default()
        .endpoint(&config.endpoint)
        .root(&config.root)
        // Apache, Nextcloud and others refuse `Depth: infinity`; walk the folders instead.
        .disable_depth_infinity(true);
    if let Some((username, password)) = credentials(config)? {
        builder = builder.username(&username).password(&password);
    }
    let timeout = Duration::from_secs(config.timeout_secs);
    Operator::new(builder)
        .map(|operator| operator.layer(TimeoutLayer::new().with_timeout(timeout).with_io_timeout(timeout)))
        .map_err(|err| DiskError::InvalidConfig(format!("Cấu hình WebDAV không hợp lệ: {err}")))
}

fn credentials(config: &WebdavDiskConfig) -> Result<Option<(String, String)>, DiskError> {
    let Some(username) = &config.username else {
        return Ok(None);
    };
    let password = config.password_encrypted.as_ref().map(decrypt_secret).transpose()?;
    Ok(Some((username.clone(), password.unwrap_or_default())))
}

/// Same URL OpenDAL builds for `path`.
fn url(config: &WebdavDiskConfig, path: &str) -> String {
    let absolute = build_rooted_absolute_path(&normalize_root(&config.root), path);
    format!(
        "{}{}",
        config.endpoint.trim_end_matches('/'),
        percent_encode_path(&absolute)
    )
}

fn authenticate(config: &WebdavDiskConfig, request: PendingRequest) -> Result<PendingRequest, DiskError> {
    Ok(match credentials(config)? {
        Some((username, password)) => request.basic_auth(username, password),
        None => request,
    })
}

/// Upload the local `file` to `path`. The parent folder must exist.
pub async fn put_file(config: &WebdavDiskConfig, path: &str, file: &Path, size: u64) -> laravel::Result<()> {
    let timeout = Duration::from_secs(config.timeout_secs.saturating_add(size / MIN_UPLOAD_BYTES_PER_SEC));
    let request = client::put(url(config, path))
        .body_file(file, "application/octet-stream")
        .timeout(timeout);
    let response = authenticate(config, request)?.await?;
    if response.successful() {
        Ok(())
    } else {
        Err(laravel::Error::msg(format!(
            "Máy chủ WebDAV trả về HTTP {} khi ghi {path}",
            response.status()
        )))
    }
}

/// Capacity from the quota properties of RFC 4331; `None` when the server does not report them.
pub async fn capacity(config: &WebdavDiskConfig) -> laravel::Result<Option<ProviderSpace>> {
    let method = Method::from_bytes(b"PROPFIND").map_err(|err| laravel::Error::msg(err.to_string()))?;
    let request = client::request(method, url(config, "/"))
        .header("depth", "0")
        .body(QUOTA_REQUEST, "application/xml")
        .timeout(QUOTA_TIMEOUT);
    let response = authenticate(config, request)?.await?;
    if !response.successful() {
        return Err(laravel::Error::msg(format!(
            "WebDAV quota request returned HTTP {}",
            response.status()
        )));
    }
    Ok(parse_quota(&response.text()))
}

/// Servers send a negative or empty value for "unknown" or "unlimited"; those count as missing.
pub fn parse_quota(xml: &str) -> Option<ProviderSpace> {
    let mut reader = Reader::from_str(xml);
    let (mut free, mut used) = (None, None);
    let mut property = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) => property = tag.local_name().as_ref().to_string(),
            Ok(Event::End(_)) => property.clear(),
            Ok(Event::Text(text)) => {
                let value = text.trim().parse::<u64>().ok();
                match property.as_str() {
                    "quota-available-bytes" => free = value,
                    "quota-used-bytes" => used = value,
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return None,
        }
    }
    (free.is_some() || used.is_some()).then(|| ProviderSpace {
        total: free.zip(used).map(|(free, used)| free.saturating_add(used)),
        used,
        free,
    })
}
