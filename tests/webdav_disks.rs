//! WebDAV disks against a small WebDAV server running in the test process: connecting from the admin
//! API, pushing files larger than one read chunk, listing without `Depth: infinity`, and capacity.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use app::models::{StorageDisk, User};
use app::services::default_disk_seed::ensure_default_disk;
use app::services::disk_registry::{self, DiskHandle, WebdavDiskConfig};
use app::services::storage::StorageError;
use app::services::{disk_usage, pinned_certificate, remote_disk, webdav_disk};
use laravel::axum::Router;
use laravel::axum::body::{Body, to_bytes};
use laravel::axum::extract::{Request as HttpRequest, State};
use laravel::axum::http::{StatusCode, header};
use laravel::axum::response::{IntoResponse, Response as HttpResponse};
use laravel::storage::{self, Bytes};
use laravel::stream::TryStreamExt;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use rustls::pki_types::PrivateKeyDer;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

/// `Basic nas:s3cret-pass`
const AUTHORIZATION: &str = "Basic bmFzOnMzY3JldC1wYXNz";
const PASSWORD: &str = "s3cret-pass";

/// Path -> content; `None` is a collection. Paths are kept as sent (percent-encoded), no trailing `/`.
#[derive(Clone, Default)]
struct Nas {
    entries: Arc<Mutex<BTreeMap<String, Option<Bytes>>>>,
    anonymous: bool,
}

impl Nas {
    fn file(&self, path: &str) -> Option<Bytes> {
        self.entries.lock().unwrap().get(path).cloned().flatten()
    }

    /// Serve on a free port; returns `http://127.0.0.1:<port>`.
    async fn serve(&self) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        self.entries.lock().unwrap().insert("/dav".to_string(), None);
        let router = Router::new().fallback(handle).with_state(self.clone());
        tokio::spawn(async move { laravel::axum::serve(listener, router).await.unwrap() });
        format!("http://{address}")
    }

    /// Serve over TLS with a self-signed certificate for `synology`, like the one a NAS ships with;
    /// returns the address and the certificate's SHA-256 fingerprint.
    async fn serve_self_signed(&self) -> (String, String) {
        let key = rcgen::generate_simple_self_signed(["synology".to_string()]).unwrap();
        let fingerprint = pinned_certificate::display(&Sha256::digest(key.cert.der()));
        let private_key = PrivateKeyDer::try_from(key.signing_key.serialize_der()).unwrap();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![key.cert.der().clone()], private_key)
            .unwrap();
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = tcp.local_addr().unwrap();
        self.entries.lock().unwrap().insert("/dav".to_string(), None);
        let router = Router::new().fallback(handle).with_state(self.clone());
        let listener = TlsListener {
            tcp,
            acceptor: TlsAcceptor::from(Arc::new(config)),
        };
        tokio::spawn(async move { laravel::axum::serve(listener, router).await.unwrap() });
        (format!("https://{address}"), fingerprint)
    }
}

struct TlsListener {
    tcp: tokio::net::TcpListener,
    acceptor: TlsAcceptor,
}

impl laravel::axum::serve::Listener for TlsListener {
    type Io = TlsStream<tokio::net::TcpStream>;
    type Addr = std::net::SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (socket, address) = self.tcp.accept().await.unwrap();
            // A client that refuses the certificate ends the handshake; wait for the next one.
            if let Ok(stream) = self.acceptor.accept(socket).await {
                return (stream, address);
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.tcp.local_addr()
    }
}

fn propstat(path: &str, content: &Option<Bytes>) -> String {
    let (href, props) = match content {
        None => (
            format!("{path}/"),
            "<D:resourcetype><D:collection/></D:resourcetype>\
             <D:quota-used-bytes>250</D:quota-used-bytes><D:quota-available-bytes>750</D:quota-available-bytes>"
                .to_string(),
        ),
        Some(bytes) => (
            path.to_string(),
            format!(
                "<D:resourcetype/><D:getcontentlength>{}</D:getcontentlength>",
                bytes.len()
            ),
        ),
    };
    format!(
        "<D:response><D:href>{href}</D:href><D:propstat><D:prop>{props}\
         <D:getlastmodified>Tue, 22 Dec 2026 08:00:00 GMT</D:getlastmodified></D:prop>\
         <D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
    )
}

async fn handle(State(nas): State<Nas>, request: HttpRequest) -> HttpResponse {
    let (parts, body) = request.into_parts();
    let header = |name: &str| {
        parts
            .headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    if !nas.anonymous && header(header::AUTHORIZATION.as_str()).as_deref() != Some(AUTHORIZATION) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let body = to_bytes(body, usize::MAX).await.unwrap();
    let path = parts.uri.path().trim_end_matches('/').to_string();
    let parent = path
        .rsplit_once('/')
        .map(|(parent, _)| parent.to_string())
        .unwrap_or_default();
    // Synology has no WebDAV outside its shared folders.
    if !path.starts_with("/dav") {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let mut entries = nas.entries.lock().unwrap();
    match parts.method.as_str() {
        "PROPFIND" => {
            let depth = header("depth");
            if depth.as_deref() == Some("infinity") {
                return StatusCode::FORBIDDEN.into_response();
            }
            let Some(own) = entries.get(&path) else {
                return StatusCode::NOT_FOUND.into_response();
            };
            let mut xml = propstat(&path, own);
            if depth.as_deref() == Some("1") {
                for (child, content) in entries.iter() {
                    if child.rsplit_once('/').is_some_and(|(dir, _)| dir == path) {
                        xml.push_str(&propstat(child, content));
                    }
                }
            }
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><D:multistatus xmlns:D=\"DAV:\">{xml}</D:multistatus>"
            );
            (
                StatusCode::MULTI_STATUS,
                [(header::CONTENT_TYPE, "application/xml")],
                xml,
            )
                .into_response()
        }
        "MKCOL" | "PUT" if !entries.contains_key(&parent) => StatusCode::CONFLICT.into_response(),
        "MKCOL" => {
            entries.insert(path, None);
            StatusCode::CREATED.into_response()
        }
        "PUT" => {
            entries.insert(path, Some(body));
            StatusCode::CREATED.into_response()
        }
        "GET" => match entries.get(&path) {
            Some(Some(bytes)) => Body::from(bytes.clone()).into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        },
        "DELETE" => match entries.remove(&path) {
            Some(_) => StatusCode::NO_CONTENT.into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

fn connection(endpoint: &str) -> Value {
    json!({
        "kind": "webdav", "name": "NAS", "endpoint": endpoint, "root": "/dav/kho",
        "username": "nas", "password": PASSWORD, "timeout_secs": 10,
    })
}

async fn create(app: &Application, admin: &User, body: Value) -> TestResponse {
    app.post("/api/v1/admin/disks/create").acting_as(admin).json(body).await
}

async fn admin() -> laravel::Result<User> {
    ensure_default_disk().await?;
    User::factory().admin().create().await
}

async fn created_disk(response: &TestResponse) -> laravel::Result<StorageDisk> {
    let id = response.json()["data"]["disk"]["id"].as_u64().expect("disk id");
    Ok(StorageDisk::find(id).await?.expect("disk"))
}

async fn open(disk: &StorageDisk) -> laravel::Result<DiskHandle> {
    disk_registry::open_disk(disk).await.map_err(StorageError::into_laravel)
}

#[laravel::test]
async fn an_admin_connects_a_webdav_disk_and_the_password_stays_secret(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let endpoint = Nas::default().serve().await;

    let response = create(&app, &admin, connection(&endpoint)).await;

    response.assert_created();
    let disk = &response.json()["data"]["disk"];
    assert_eq!(disk["driver"], "webdav");
    assert_eq!(disk["provider"], "webdav");
    assert_eq!(
        disk["config"],
        json!({
            "endpoint": endpoint, "root": "/dav/kho", "username": "nas", "has_password": true, "timeout_secs": 10,
            "tls_version": null, "proxy": null, "cert_sha256": null,
        })
    );
    assert!(!response.json().to_string().contains(PASSWORD));
    let stored = created_disk(&response).await?;
    assert!(
        !stored.config.to_string().contains(PASSWORD),
        "the password is stored encrypted"
    );
    Ok(())
}

#[laravel::test]
async fn an_anonymous_webdav_disk_needs_no_account(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas {
        anonymous: true,
        ..Nas::default()
    };
    let endpoint = nas.serve().await;

    let body = json!({ "kind": "webdav", "name": "NAS", "endpoint": endpoint, "root": "/dav" });

    create(&app, &admin, body).await.assert_created();
    Ok(())
}

#[laravel::test]
async fn bad_connection_details_are_rejected(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let endpoint = Nas::default().serve().await;
    let with = |field: &str, value: Value| {
        let mut body = connection(&endpoint);
        body[field] = value;
        body
    };

    let wrong_password = create(&app, &admin, with("password", json!("nope"))).await;
    wrong_password.assert_bad_request();
    let message = wrong_password.json()["message"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(message.contains("tài khoản"), "unexpected message: {message}");

    let outside_a_share = create(&app, &admin, with("root", json!(""))).await;
    outside_a_share.assert_bad_request();
    let message = outside_a_share.json()["message"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(message.contains("thư mục chia sẻ"), "unexpected message: {message}");

    for (field, value) in [
        ("endpoint", Value::Null),
        ("endpoint", json!("ftp://127.0.0.1")),
        ("endpoint", json!("http://nas:secret@127.0.0.1")),
        ("endpoint", json!("http://127.0.0.1/dav?x=1")),
        ("username", Value::Null),
        ("timeout_secs", json!(0)),
        ("timeout_secs", json!(100_000)),
        ("tls_version", json!("1.1")),
        ("proxy", json!("socks5://127.0.0.1:1080")),
        ("cert_sha256", json!("ab".repeat(32))), // no certificate on plain HTTP
        ("proxy", json!("http://user:secret@127.0.0.1:3128")),
    ] {
        create(&app, &admin, with(field, value)).await.assert_bad_request();
    }
    Ok(())
}

#[laravel::test]
async fn a_large_file_with_a_special_name_round_trips(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas::default();
    let endpoint = nas.serve().await;
    let disk = created_disk(&create(&app, &admin, connection(&endpoint)).await).await?;
    let handle = open(&disk).await?;
    // Several read chunks: a WebDAV upload is one PUT, never a series of writes.
    let content = Bytes::from((0..5_000_000_u32).map(|i| (i % 251) as u8).collect::<Vec<_>>());
    let path = "files/báo cáo {1} #2.bin";

    handle.put(path, content.clone()).await?;
    remote_disk::sync_due().await?;

    let sent = "/dav/kho/files/b%C3%A1o%20c%C3%A1o%20%7B1%7D%20%232.bin";
    assert!(
        nas.file(sent).is_some_and(|bytes| bytes == content),
        "the NAS has every byte"
    );

    // Drop the cached copy, so the read has to come from the NAS.
    let cached = storage::disk("remote_cache")?;
    cached.delete(&format!("remote/{}/read/{path}", disk.id)).await?;
    assert!(handle.get_with_limit(path, 10_000_000).await? == content);

    let listed: Vec<String> = handle.all_files("files").try_collect().await?;
    assert_eq!(listed, [path], "listing works on servers that refuse Depth: infinity");

    handle.delete(path).await?;
    remote_disk::sync_due().await?;
    assert!(nas.file(sent).is_none());
    Ok(())
}

/// The fake NAS answers for any host, so it stands in for an HTTP proxy: `nas.invalid` never resolves,
/// and every request (listing, upload, download, quota) only works when it is sent to the proxy.
#[laravel::test]
async fn every_request_goes_through_the_proxy(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas::default();
    let mut body = connection("http://nas.invalid");
    body["proxy"] = json!(nas.serve().await);
    let response = create(&app, &admin, body).await;
    response.assert_created();
    let disk = created_disk(&response).await?;
    let handle = open(&disk).await?;

    handle.put("files/a.txt", Bytes::from_static(b"hello")).await?;
    remote_disk::sync_due().await?;
    assert_eq!(nas.file("/dav/kho/files/a.txt").as_deref(), Some(&b"hello"[..]));

    storage::disk("remote_cache")?
        .delete(&format!("remote/{}/read/files/a.txt", disk.id))
        .await?;
    assert_eq!(handle.get_with_limit("files/a.txt", 1024).await?, "hello");

    disk_usage::invalidate(disk.id);
    let usage = disk_usage::usage(&disk).await?;
    disk_usage::invalidate(disk.id);
    assert_eq!(usage.total, Some(1000));
    Ok(())
}

#[laravel::test]
async fn a_self_signed_certificate_is_trusted_only_by_its_fingerprint(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas::default();
    let (endpoint, fingerprint) = nas.serve_self_signed().await;
    let with_pin = |pin: Value| {
        let mut body = connection(&endpoint);
        body["cert_sha256"] = pin;
        body
    };

    // No pin or the wrong one: refused, and the message says which certificate the server showed.
    for pin in [Value::Null, json!("ab".repeat(32))] {
        let response = create(&app, &admin, with_pin(pin)).await;
        response.assert_bad_request();
        let message = response.json()["message"].as_str().unwrap_or_default().to_string();
        assert!(message.contains(&fingerprint), "unexpected message: {message}");
    }
    assert_eq!(nas.entries.lock().unwrap().len(), 1, "nothing reached the server");
    create(&app, &admin, with_pin(json!("AB:CD")))
        .await
        .assert_bad_request();

    let response = create(&app, &admin, with_pin(json!(fingerprint))).await;
    response.assert_created();
    let disk = created_disk(&response).await?;

    // Uploads and the quota request do not go through OpenDAL and need the pin as well.
    open(&disk)
        .await?
        .put("files/a.txt", Bytes::from_static(b"hello"))
        .await?;
    remote_disk::sync_due().await?;
    assert_eq!(nas.file("/dav/kho/files/a.txt").as_deref(), Some(&b"hello"[..]));
    disk_usage::invalidate(disk.id);
    let usage = disk_usage::usage(&disk).await?;
    disk_usage::invalidate(disk.id);
    assert_eq!(usage.total, Some(1000));
    Ok(())
}

#[laravel::test]
async fn the_first_certificate_is_remembered_only_when_asked_and_needed(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let (endpoint, fingerprint) = Nas::default().serve_self_signed().await;
    let trusting = |endpoint: &str| {
        let mut body = connection(endpoint);
        body["trust_first_certificate"] = json!(true);
        body
    };

    let response = create(&app, &admin, trusting(&endpoint)).await;
    response.assert_created();
    let mut disk = created_disk(&response).await?;
    assert_eq!(
        disk.config["cert_sha256"],
        json!(pinned_certificate::normalize(&fingerprint))
    );

    // Another certificate later on is refused, not remembered again.
    let (impostor, _) = Nas::default().serve_self_signed().await;
    disk.config["endpoint"] = json!(impostor);
    let refused = remote_disk::probe(&disk).await.unwrap_err();
    assert!(refused.contains("không khớp vân tay"), "unexpected message: {refused}");

    // A fingerprint typed by the admin wins over the option.
    let mut wrong_pin = trusting(&endpoint);
    wrong_pin["cert_sha256"] = json!("ab".repeat(32));
    create(&app, &admin, wrong_pin).await.assert_bad_request();

    // Nothing to remember without an untrusted certificate.
    let response = create(&app, &admin, trusting(&Nas::default().serve().await)).await;
    response.assert_created();
    assert_eq!(created_disk(&response).await?.config["cert_sha256"], Value::Null);
    Ok(())
}

/// Records the TLS versions a client offers in its first message, then hangs up.
async fn offered_tls_versions(version: Option<&str>) -> Vec<u16> {
    use tokio::io::AsyncReadExt;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = WebdavDiskConfig {
        endpoint: format!("https://{}", listener.local_addr().unwrap()),
        root: String::new(),
        username: None,
        password_encrypted: None,
        timeout_secs: 5,
        tls_version: version.map(str::to_string),
        proxy: None,
        cert_sha256: None,
    };
    let hello = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut header = [0; 5];
        socket.read_exact(&mut header).await.unwrap();
        let mut hello = vec![0; usize::from(u16::from_be_bytes([header[3], header[4]]))];
        socket.read_exact(&mut hello).await.unwrap();
        hello
    });
    let operator = webdav_disk::operator(&config).unwrap();
    assert!(operator.list("/").await.is_err());
    supported_versions(&hello.await.unwrap())
}

/// The `supported_versions` extension (43) of a ClientHello.
fn supported_versions(hello: &[u8]) -> Vec<u16> {
    let u16_at = |at: usize| usize::from(u16::from_be_bytes([hello[at], hello[at + 1]]));
    let mut at = 4 + 2 + 32; // handshake header, legacy version, random
    at += 1 + usize::from(hello[at]); // session id
    at += 2 + u16_at(at); // cipher suites
    at += 1 + usize::from(hello[at]); // compression methods
    at += 2;
    while at < hello.len() {
        let (kind, length) = (u16_at(at), u16_at(at + 2));
        if kind == 43 {
            return hello[at + 5..at + 4 + length]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair))
                .collect();
        }
        at += 4 + length;
    }
    Vec::new()
}

#[laravel::test]
async fn the_tls_version_of_the_disk_is_the_only_one_offered(_app: Application) {
    const TLS_1_2: u16 = 0x0303;
    const TLS_1_3: u16 = 0x0304;

    assert_eq!(offered_tls_versions(Some("1.2")).await, [TLS_1_2]);
    assert_eq!(offered_tls_versions(Some("1.3")).await, [TLS_1_3]);
    let automatic = offered_tls_versions(None).await;
    assert!(automatic.contains(&TLS_1_2) && automatic.contains(&TLS_1_3));
}

#[laravel::test]
async fn capacity_comes_from_the_webdav_quota(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let endpoint = Nas::default().serve().await;
    let disk = created_disk(&create(&app, &admin, connection(&endpoint)).await).await?;

    disk_usage::invalidate(disk.id);
    let usage = disk_usage::usage(&disk).await?;
    disk_usage::invalidate(disk.id);

    assert_eq!((usage.total, usage.free, usage.used), (Some(1000), Some(750), 250));
    Ok(())
}
