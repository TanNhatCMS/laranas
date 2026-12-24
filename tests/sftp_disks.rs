//! SFTP disks against a real SSH server running in the test process: connecting from the admin API with
//! a password or a key, refusing an unknown host key, and round-tripping files through the cache.
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use app::models::{StorageDisk, User};
use app::modules::temp_dir;
use app::services::default_disk_seed::ensure_default_disk;
use app::services::storage::StorageError;
use app::services::{disk_registry, remote_disk};
use laravel::storage::{self, Bytes};
use laravel::stream::TryStreamExt;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use russh::keys::ssh_key::LineEnding;
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{PrivateKey, PublicKey};
use russh::server::{Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, FileMode, Handle, Name, OpenFlags, SftpHandle, SftpString, Status, StatusCode,
};
use serde_json::Value;

const PASSWORD: &str = "s3cret-pass";
const HOME: &str = "/home/nas";

fn key(seed: u8) -> PrivateKey {
    PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]))
}

/// Absolute path -> content; `None` is a directory.
type Entries = Arc<Mutex<BTreeMap<String, Option<Vec<u8>>>>>;

#[derive(Clone)]
struct Nas {
    entries: Entries,
    authorized_key: PublicKey,
    channels: Arc<Mutex<HashMap<ChannelId, Channel<Msg>>>>,
}

impl Nas {
    fn new() -> Self {
        let folders = ["/", "/home", HOME].map(|path| (path.to_string(), None));
        Self {
            entries: Arc::new(Mutex::new(folders.into())),
            authorized_key: key(2).public_key().clone(),
            channels: Arc::default(),
        }
    }

    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.entries.lock().unwrap().get(path).cloned().flatten()
    }

    /// Serve on a free port of 127.0.0.1 and return it.
    async fn serve(&self) -> u16 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let config = Arc::new(russh::server::Config {
            keys: vec![key(1)],
            auth_rejection_time: std::time::Duration::ZERO,
            ..Default::default()
        });
        let nas = self.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let session = Nas {
                    channels: Arc::default(),
                    ..nas.clone()
                };
                let config = config.clone();
                tokio::spawn(async move {
                    if let Ok(running) = russh::server::run_stream(config, socket, session).await {
                        let _ = running.await;
                    }
                });
            }
        });
        port
    }
}

impl russh::server::Handler for Nas {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == "nas" && password == PASSWORD {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn auth_publickey(&mut self, user: &str, key: VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        Ok(
            if user == "nas" && key.public_key.key_data() == self.authorized_key.key_data() {
                Auth::Accept
            } else {
                Auth::reject()
            },
        )
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.lock().unwrap().insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(&mut self, id: ChannelId, name: &str, session: &mut Session) -> Result<(), Self::Error> {
        let channel = self.channels.lock().unwrap().remove(&id);
        match channel {
            Some(channel) if name == "sftp" => {
                session.channel_success(id)?;
                let sftp = Sftp {
                    entries: self.entries.clone(),
                    listed: Vec::new(),
                };
                russh_sftp::server::run(channel.into_stream(), sftp).await;
            }
            _ => session.channel_failure(id)?,
        }
        Ok(())
    }
}

/// One SFTP session. A handle is the path itself.
struct Sftp {
    entries: Entries,
    /// Directories whose single `readdir` reply was already sent.
    listed: Vec<String>,
}

fn absolute(path: &[u8]) -> String {
    let path = std::str::from_utf8(path).unwrap();
    let path = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("{HOME}/{path}")
    };
    match path.trim_end_matches("/.").trim_end_matches('/') {
        "" => "/".to_string(),
        path => path.to_string(),
    }
}

fn parent(path: &str) -> &str {
    match path.rsplit_once('/') {
        Some(("", _)) | None => "/",
        Some((parent, _)) => parent,
    }
}

fn attributes(content: &Option<Vec<u8>>) -> FileAttributes {
    let mut attrs = FileAttributes::empty();
    match content {
        Some(bytes) => {
            attrs.size = Some(bytes.len() as u64);
            attrs.set_type(FileMode::REG);
        }
        None => attrs.set_type(FileMode::DIR),
    }
    attrs
}

fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}

impl russh_sftp::server::Handler for Sftp {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn stat(&mut self, id: u32, path: SftpString) -> Result<Attrs, Self::Error> {
        let entries = self.entries.lock().unwrap();
        let content = entries.get(&absolute(&path)).ok_or(StatusCode::NoSuchFile)?;
        Ok(Attrs {
            id,
            attrs: attributes(content),
        })
    }

    async fn lstat(&mut self, id: u32, path: SftpString) -> Result<Attrs, Self::Error> {
        self.stat(id, path).await
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs, Self::Error> {
        self.stat(id, SftpString::from(handle.as_bytes())).await
    }

    async fn mkdir(&mut self, id: u32, path: SftpString, _: FileAttributes) -> Result<Status, Self::Error> {
        let path = absolute(&path);
        let mut entries = self.entries.lock().unwrap();
        if !entries.contains_key(parent(&path)) {
            return Err(StatusCode::NoSuchFile);
        }
        if entries.contains_key(&path) {
            return Err(StatusCode::Failure);
        }
        entries.insert(path, None);
        Ok(ok(id))
    }

    async fn open(
        &mut self,
        id: u32,
        path: SftpString,
        flags: OpenFlags,
        _: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        let path = absolute(&path);
        let mut entries = self.entries.lock().unwrap();
        let known = entries.contains_key(&path);
        if !known && (!flags.contains(OpenFlags::CREATE) || !entries.contains_key(parent(&path))) {
            return Err(StatusCode::NoSuchFile);
        }
        if !known || flags.contains(OpenFlags::TRUNCATE) {
            entries.insert(path.clone(), Some(Vec::new()));
        }
        Ok(Handle {
            id,
            handle: path.into(),
        })
    }

    async fn read(&mut self, id: u32, handle: SftpHandle, offset: u64, len: u32) -> Result<Data, Self::Error> {
        let entries = self.entries.lock().unwrap();
        let bytes = entries
            .get(&absolute(handle.as_bytes()))
            .and_then(Option::as_ref)
            .ok_or(StatusCode::NoSuchFile)?;
        let start = offset as usize;
        if start >= bytes.len() {
            return Err(StatusCode::Eof);
        }
        let end = bytes.len().min(start + len as usize);
        Ok(Data {
            id,
            data: bytes[start..end].to_vec(),
        })
    }

    async fn write(&mut self, id: u32, handle: SftpHandle, offset: u64, data: Vec<u8>) -> Result<Status, Self::Error> {
        let mut entries = self.entries.lock().unwrap();
        let bytes = entries
            .get_mut(&absolute(handle.as_bytes()))
            .and_then(Option::as_mut)
            .ok_or(StatusCode::NoSuchFile)?;
        let start = offset as usize;
        let end = start + data.len();
        if bytes.len() < end {
            bytes.resize(end, 0);
        }
        bytes[start..end].copy_from_slice(&data);
        Ok(ok(id))
    }

    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, Self::Error> {
        Ok(ok(id))
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<Handle, Self::Error> {
        let path = absolute(&path);
        if self.entries.lock().unwrap().get(&path) != Some(&None) {
            return Err(StatusCode::NoSuchFile);
        }
        self.listed.retain(|listed| *listed != path);
        Ok(Handle {
            id,
            handle: path.into(),
        })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, Self::Error> {
        let path = absolute(handle.as_bytes());
        if self.listed.contains(&path) {
            return Err(StatusCode::Eof);
        }
        let mut files = vec![File::new(".", attributes(&None)), File::new("..", attributes(&None))];
        for (child, content) in self.entries.lock().unwrap().iter() {
            if child != "/" && parent(child) == path {
                files.push(File::new(child.rsplit('/').next().unwrap(), attributes(content)));
            }
        }
        self.listed.push(path);
        Ok(Name { id, files })
    }

    async fn remove(&mut self, id: u32, path: SftpString) -> Result<Status, Self::Error> {
        match self.entries.lock().unwrap().remove(&absolute(&path)) {
            Some(_) => Ok(ok(id)),
            None => Err(StatusCode::NoSuchFile),
        }
    }
}

/// `accept` keeps the tests away from the `known_hosts` file of whoever runs them.
fn connection(port: u16) -> Value {
    json!({
        "kind": "sftp", "name": "NAS", "host": "127.0.0.1", "port": port, "root": "/srv/kho",
        "username": "nas", "password": PASSWORD, "known_hosts": "accept",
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

fn message(response: &TestResponse) -> String {
    response.json()["message"].as_str().unwrap_or_default().to_string()
}

#[laravel::test]
async fn an_admin_connects_an_sftp_disk_and_the_password_stays_secret(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let port = Nas::new().serve().await;

    let response = create(&app, &admin, connection(port)).await;

    response.assert_created();
    assert_eq!(response.json()["data"]["disk"]["driver"], "sftp");
    assert!(!response.json().to_string().contains(PASSWORD));
    let stored = created_disk(&response).await?;
    assert!(
        !stored.config.to_string().contains(PASSWORD),
        "the password is stored encrypted"
    );
    Ok(())
}

#[laravel::test]
async fn an_sftp_disk_signs_in_with_a_key_file(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas::new();
    let port = nas.serve().await;
    let keys = temp_dir::scratch_in(&std::env::temp_dir()).expect("scratch directory");
    let with_key = |name: &str| {
        let mut body = connection(port);
        body["password"] = Value::Null;
        body["key_path"] = json!(keys.path().join(name));
        // No root: files go to the home directory of the account.
        body["root"] = Value::Null;
        body
    };
    for (name, seed) in [("authorized", 2), ("stranger", 3)] {
        let pem = key(seed).to_openssh(LineEnding::LF).unwrap();
        std::fs::write(keys.path().join(name), pem.as_bytes())?;
    }

    let stranger = create(&app, &admin, with_key("stranger")).await;
    stranger.assert_bad_request();
    assert!(message(&stranger).contains("khóa SSH"), "{}", message(&stranger));

    let missing = create(&app, &admin, with_key("missing")).await;
    missing.assert_bad_request();
    assert!(message(&missing).contains("tệp khóa SSH"), "{}", message(&missing));

    let response = create(&app, &admin, with_key("authorized")).await;
    response.assert_created();
    let disk = created_disk(&response).await?;
    let handle = disk_registry::open_disk(&disk)
        .await
        .map_err(StorageError::into_laravel)?;
    handle.put("files/a.txt", Bytes::from_static(b"hello")).await?;
    remote_disk::sync_due().await?;
    assert_eq!(nas.file(&format!("{HOME}/files/a.txt")).as_deref(), Some(&b"hello"[..]));
    Ok(())
}

#[laravel::test]
async fn bad_connection_details_are_rejected(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let port = Nas::new().serve().await;
    let with = |field: &str, value: Value| {
        let mut body = connection(port);
        body[field] = value;
        body
    };

    let wrong_password = create(&app, &admin, with("password", json!("nope"))).await;
    wrong_password.assert_bad_request();
    assert!(
        message(&wrong_password).contains("mật khẩu"),
        "{}",
        message(&wrong_password)
    );

    // The port is new, so no known_hosts file has it; `strict` never writes to one.
    let unknown_host = create(&app, &admin, with("known_hosts", json!("strict"))).await;
    unknown_host.assert_bad_request();
    assert!(
        message(&unknown_host).contains("không xác minh được khóa của máy chủ"),
        "a host key problem must not read like a wrong password: {}",
        message(&unknown_host)
    );

    for (field, value) in [
        ("host", Value::Null),
        ("username", Value::Null),
        ("password", Value::Null),
        ("key_path", json!("/etc/laranas/id")),
        ("known_hosts", json!("whatever")),
    ] {
        create(&app, &admin, with(field, value)).await.assert_bad_request();
    }
    Ok(())
}

#[laravel::test]
async fn a_large_file_with_a_special_name_round_trips(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas::new();
    let port = nas.serve().await;
    let disk = created_disk(&create(&app, &admin, connection(port)).await).await?;
    let handle = disk_registry::open_disk(&disk)
        .await
        .map_err(StorageError::into_laravel)?;
    let content = Bytes::from((0..5_000_000_u32).map(|i| (i % 251) as u8).collect::<Vec<_>>());
    let path = "files/báo cáo {1} #2.bin";

    handle.put(path, content.clone()).await?;
    remote_disk::sync_due().await?;

    let sent = format!("/srv/kho/{path}");
    assert!(
        nas.file(&sent).is_some_and(|bytes| bytes == content),
        "the NAS has every byte"
    );

    // Drop the cached copy, so the read has to come from the NAS.
    let cached = storage::disk("remote_cache")?;
    cached.delete(&format!("remote/{}/read/{path}", disk.id)).await?;
    assert!(handle.get_with_limit(path, 10_000_000).await? == content);

    let listed: Vec<String> = handle.all_files("files").try_collect().await?;
    assert_eq!(listed, [path]);

    handle.delete(path).await?;
    remote_disk::sync_due().await?;
    assert!(nas.file(&sent).is_none());
    Ok(())
}
