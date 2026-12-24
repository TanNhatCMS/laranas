//! WebDAV side of a remote disk (`remote_disk` owns the cache and the sync queue).
//!
//! OpenDAL serves reads, listings and deletes. Uploads do not go through it: its WebDAV writer takes
//! the whole file as one buffer, so `put_file` streams the cache file from disk in a single PUT.
use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use laravel::axum::http::{Method, Uri};
use laravel::http::client::reqwest::{self, ClientBuilder, Proxy, tls};
use laravel::http::client::{self, PendingRequest};
use opendal::layers::TimeoutLayer;
use opendal::raw::{build_rooted_absolute_path, normalize_root, percent_encode_path};
use opendal::{HttpTransporter, Operator};
use opendal_http_transport_reqwest::ReqwestTransport;
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::services::disk_capacity::ProviderSpace;
use crate::services::disk_registry::{DiskError, WebdavDiskConfig, decrypt_secret};
use crate::services::{messages, pinned_certificate};

pub const DEFAULT_TIMEOUT_SECS: u64 = 30;
pub const MAX_TIMEOUT_SECS: u64 = 600;
/// Slowest upload that is still allowed to finish: a PUT gets extra time for its size.
const MIN_UPLOAD_BYTES_PER_SEC: u64 = 64 * 1024;
const QUOTA_TIMEOUT: Duration = Duration::from_secs(5);
const CERTIFICATE_TIMEOUT: Duration = Duration::from_secs(10);
const QUOTA_REQUEST: &str = r#"<?xml version="1.0" encoding="utf-8"?><D:propfind xmlns:D="DAV:"><D:prop><D:quota-available-bytes/><D:quota-used-bytes/></D:prop></D:propfind>"#;

/// `http(s)://host[:port][/path]`, without credentials or a query: the account has its own fields.
pub fn validate_endpoint(endpoint: &str) -> Result<(), DiskError> {
    if is_plain_url(endpoint) {
        Ok(())
    } else {
        Err(DiskError::InvalidConfig(
            "Địa chỉ WebDAV phải có dạng http(s)://máy-chủ[:cổng], không kèm tài khoản hay tham số.".to_string(),
        ))
    }
}

pub fn validate_proxy(proxy: &str) -> Result<(), DiskError> {
    if is_plain_url(proxy) && Proxy::all(proxy).is_ok() {
        Ok(())
    } else {
        Err(DiskError::InvalidConfig(
            "Proxy phải có dạng http(s)://máy-chủ[:cổng], không kèm tài khoản.".to_string(),
        ))
    }
}

/// Only what rustls can speak: TLS 1.1 and older are broken and not offered.
pub fn validate_tls_version(version: &str) -> Result<(), DiskError> {
    if matches!(version, "1.2" | "1.3") {
        Ok(())
    } else {
        Err(DiskError::InvalidConfig(
            "Phiên bản TLS phải là 1.2 hoặc 1.3 (bỏ trống = tự động).".to_string(),
        ))
    }
}

/// The fingerprint in its stored form. Without TLS there is no certificate to check, so refuse it there.
pub fn validate_fingerprint(fingerprint: &str, endpoint: &str) -> Result<String, DiskError> {
    if !endpoint.to_ascii_lowercase().starts_with("https://") {
        return Err(DiskError::InvalidConfig(
            "Vân tay chứng chỉ chỉ dùng được với địa chỉ https://.".to_string(),
        ));
    }
    pinned_certificate::normalize(fingerprint).ok_or_else(|| {
        DiskError::InvalidConfig(
            "Vân tay chứng chỉ phải là SHA-256, gồm 64 ký tự hex (có thể có dấu hai chấm).".to_string(),
        )
    })
}

fn is_plain_url(url: &str) -> bool {
    let valid = url.parse::<Uri>().is_ok_and(|uri| {
        matches!(uri.scheme_str(), Some("http" | "https"))
            && uri.host().is_some_and(|host| !host.is_empty())
            && uri
                .authority()
                .is_some_and(|authority| !authority.as_str().contains('@'))
            && uri.query().is_none()
    });
    valid && !url.contains('#')
}

/// How to reach the server; every value was validated when the disk was created.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Connection {
    tls_version: Option<String>,
    proxy: Option<String>,
    cert_sha256: Option<String>,
}

impl Connection {
    /// `None` = nothing to change on the default client.
    fn of(config: &WebdavDiskConfig) -> Option<Self> {
        let connection = Self {
            tls_version: config.tls_version.clone(),
            proxy: config.proxy.clone(),
            cert_sha256: config.cert_sha256.clone(),
        };
        (connection != Self::default()).then_some(connection)
    }

    fn configure(&self, builder: ClientBuilder) -> ClientBuilder {
        let tls_version = self.tls_version.as_deref();
        let builder = match (&self.cert_sha256, tls_version) {
            (Some(pin), _) => builder.tls_backend_preconfigured(pinned_certificate::client_config(pin, tls_version)),
            (None, Some("1.2")) => builder.tls_version_max(tls::Version::TLS_1_2),
            (None, Some("1.3")) => builder.tls_version_min(tls::Version::TLS_1_3),
            _ => builder,
        };
        self.through_proxy(builder)
    }

    fn through_proxy(&self, builder: ClientBuilder) -> ClientBuilder {
        match self.proxy.as_deref().map(Proxy::all) {
            Some(Ok(proxy)) => builder.proxy(proxy),
            _ => builder,
        }
    }
}

/// The client OpenDAL uses for a disk with its own connection settings, one per combination so its
/// connections are reused; `None` = OpenDAL's own shared client.
fn transport(config: &WebdavDiskConfig) -> Result<Option<reqwest::Client>, DiskError> {
    static CLIENTS: LazyLock<Mutex<HashMap<Connection, reqwest::Client>>> = LazyLock::new(Mutex::default);

    let Some(connection) = Connection::of(config) else {
        return Ok(None);
    };
    let mut clients = CLIENTS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(client) = clients.get(&connection) {
        return Ok(Some(client.clone()));
    }
    let client = connection
        .configure(reqwest::Client::builder())
        .build()
        .map_err(|err| DiskError::InvalidConfig(format!("Cấu hình TLS hoặc proxy không hợp lệ: {err}")))?;
    clients.insert(connection, client.clone());
    Ok(Some(client))
}

/// Explain a request that failed because the server's certificate is not trusted, with the fingerprint
/// the admin has to compare; `None` when the failure has another cause.
pub async fn certificate_problem(config: &WebdavDiskConfig) -> Option<String> {
    let fingerprint = untrusted_fingerprint(config).await?;
    Some(messages::webdav_certificate(config.cert_sha256.is_some(), &fingerprint))
}

/// Fingerprint of the server's certificate when this disk does not trust it. The account is not sent.
async fn untrusted_fingerprint(config: &WebdavDiskConfig) -> Option<String> {
    let connection = Connection::of(config).unwrap_or_default();
    // OpenDAL drops the cause of a failed request, so ask again without the account and look at it.
    let client = connection.configure(reqwest::Client::builder());
    let err = client
        .timeout(CERTIFICATE_TIMEOUT)
        .build()
        .ok()?
        .head(&config.endpoint)
        .send()
        .await
        .err()?;
    if !format!("{err:?}").contains("InvalidCertificate") {
        return None;
    }
    // The capturing verifier refuses every certificate.
    let (tls, seen) = pinned_certificate::capturing_config(config.tls_version.as_deref());
    let builder = reqwest::Client::builder().tls_backend_preconfigured(tls);
    let client = connection
        .through_proxy(builder)
        .timeout(CERTIFICATE_TIMEOUT)
        .build()
        .ok()?;
    let _refused = client.head(&config.endpoint).send().await;
    seen.fingerprint()
}

/// Trust on first use, like `known_hosts = add` of SFTP: pin the certificate the server shows now, unless
/// it is already trusted (pinning a certificate from an authority would break at its next renewal).
pub async fn pin_first_certificate(config: &mut WebdavDiskConfig) {
    if config.cert_sha256.is_none()
        && let Some(fingerprint) = untrusted_fingerprint(config).await
    {
        config.cert_sha256 = pinned_certificate::normalize(&fingerprint);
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
    let mut operator = Operator::new(builder)
        .map_err(|err| DiskError::InvalidConfig(format!("Cấu hình WebDAV không hợp lệ: {err}")))?
        .layer(TimeoutLayer::new().with_timeout(timeout).with_io_timeout(timeout));
    if let Some(client) = transport(config)? {
        let context = operator
            .base_context()
            .with_http_transport(HttpTransporter::new(ReqwestTransport::new(client)));
        operator = operator.with_context(context);
    }
    Ok(operator)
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

/// Add the account and connection settings of the disk to a request sent outside OpenDAL.
fn prepare(config: &WebdavDiskConfig, mut request: PendingRequest) -> Result<PendingRequest, DiskError> {
    if let Some(connection) = Connection::of(config) {
        request = request.configure_transport(move |builder| connection.configure(builder));
    }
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
    let response = prepare(config, request)?.await?;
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
    let response = prepare(config, request)?.await?;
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
