//! WebDAV disks against a small WebDAV server running in the test process: connecting from the admin
//! API, pushing files larger than one read chunk, listing without `Depth: infinity`, and capacity.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use app::models::{StorageDisk, User};
use app::services::default_disk_seed::ensure_default_disk;
use app::services::disk_registry::{self, DiskHandle};
use app::services::storage::StorageError;
use app::services::{disk_usage, remote_disk};
use laravel::axum::Router;
use laravel::axum::body::{Body, to_bytes};
use laravel::axum::extract::{Request as HttpRequest, State};
use laravel::axum::http::{StatusCode, header};
use laravel::axum::response::{IntoResponse, Response as HttpResponse};
use laravel::storage::{self, Bytes};
use laravel::stream::TryStreamExt;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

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
    let _cache = storage::fake("local")?;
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
    let _cache = storage::fake("local")?;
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
    let _cache = storage::fake("local")?;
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

    for (field, value) in [
        ("endpoint", Value::Null),
        ("endpoint", json!("ftp://127.0.0.1")),
        ("endpoint", json!("http://nas:secret@127.0.0.1")),
        ("endpoint", json!("http://127.0.0.1/dav?x=1")),
        ("username", Value::Null),
        ("timeout_secs", json!(0)),
        ("timeout_secs", json!(100_000)),
    ] {
        create(&app, &admin, with(field, value)).await.assert_bad_request();
    }
    Ok(())
}

#[laravel::test]
async fn a_large_file_with_a_special_name_round_trips(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("local")?;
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
    let cached = storage::disk("local")?;
    cached.delete(&format!("remote/{}/read/{path}", disk.id)).await?;
    assert!(handle.get_with_limit(path, 10_000_000).await? == content);

    let listed: Vec<String> = handle.all_files("files").try_collect().await?;
    assert_eq!(listed, [path], "listing works on servers that refuse Depth: infinity");

    handle.delete(path).await?;
    remote_disk::sync_due().await?;
    assert!(nas.file(sent).is_none());
    Ok(())
}

#[laravel::test]
async fn capacity_comes_from_the_webdav_quota(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("local")?;
    let admin = admin().await?;
    let endpoint = Nas::default().serve().await;
    let disk = created_disk(&create(&app, &admin, connection(&endpoint)).await).await?;

    disk_usage::invalidate(disk.id);
    let usage = disk_usage::usage(&disk).await?;
    disk_usage::invalidate(disk.id);

    assert_eq!((usage.total, usage.free, usage.used), (Some(1000), Some(750), 250));
    Ok(())
}
