//! FTP disks against a real FTP server running in the test process: connecting from the admin API with
//! an account or anonymously, never sending a password in clear text unless asked to, and
//! round-tripping files through the cache.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use app::models::{StorageDisk, User};
use app::services::default_disk_seed::ensure_default_disk;
use app::services::storage::StorageError;
use app::services::{disk_registry, remote_disk};
use laravel::storage::{self, Bytes};
use laravel::stream::TryStreamExt;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const PASSWORD: &str = "s3cret-pass";

/// Absolute path -> content; `None` is a directory.
type Entries = Arc<Mutex<BTreeMap<String, Option<Vec<u8>>>>>;

#[derive(Clone)]
struct Nas {
    entries: Entries,
    commands: Arc<Mutex<Vec<String>>>,
    /// Like IIS: refuse to rename a file over an existing one.
    refuses_overwrite: bool,
    read_only: bool,
}

impl Nas {
    fn new() -> Self {
        Self {
            entries: Arc::new(Mutex::new([("/".to_string(), None)].into())),
            commands: Arc::default(),
            refuses_overwrite: false,
            read_only: false,
        }
    }

    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.entries.lock().unwrap().get(path).cloned().flatten()
    }

    fn files(&self) -> Vec<String> {
        let entries = self.entries.lock().unwrap();
        let files = entries.iter().filter(|(_, content)| content.is_some());
        files.map(|(path, _)| path.clone()).collect()
    }

    fn received(&self, command: &str) -> bool {
        self.commands.lock().unwrap().iter().any(|line| line == command)
    }

    /// Serve on a free port of 127.0.0.1 and return it.
    async fn serve(&self) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let nas = self.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let nas = nas.clone();
                tokio::spawn(async move {
                    // A client that hangs up ends the session with an error; nothing to do about it.
                    let _ = nas.session(socket).await;
                });
            }
        });
        port
    }

    async fn session(&self, socket: TcpStream) -> std::io::Result<()> {
        let (reader, mut control) = socket.into_split();
        let mut lines = BufReader::new(reader).lines();
        let mut session = Session::default();
        control.write_all(b"220 ready\r\n").await?;
        while let Some(line) = lines.next_line().await? {
            self.commands.lock().unwrap().push(line.clone());
            let (command, argument) = line.split_once(' ').unwrap_or((&line, ""));
            let reply = match command {
                "PASV" => {
                    let listener = TcpListener::bind("127.0.0.1:0").await?;
                    let port = listener.local_addr()?.port();
                    session.data = Some(listener);
                    format!("227 Entering Passive Mode (127,0,0,1,{},{})", port / 256, port % 256)
                }
                "LIST" | "RETR" | "APPE" if session.signed_in => match self.open(&session, command, argument) {
                    Ok(bytes) => {
                        control.write_all(b"150 opening data connection\r\n").await?;
                        let (mut data, _) = session.data.take().expect("PASV comes first").accept().await?;
                        if command == "APPE" {
                            let mut sent = Vec::new();
                            data.read_to_end(&mut sent).await?;
                            let mut entries = self.entries.lock().unwrap();
                            let file = entries.entry(session.absolute(argument)).or_insert(Some(Vec::new()));
                            file.as_mut().expect("a file").extend(sent);
                        } else {
                            data.write_all(&bytes).await?;
                            data.shutdown().await?;
                        }
                        session.offset = 0;
                        "226 done".to_string()
                    }
                    Err(reply) => reply.to_string(),
                },
                _ => self.reply(&mut session, command, argument).to_string(),
            };
            control.write_all(format!("{reply}\r\n").as_bytes()).await?;
        }
        Ok(())
    }

    /// Bytes to send for `LIST` and `RETR`, or the refusal.
    fn open(&self, session: &Session, command: &str, argument: &str) -> Result<Vec<u8>, &'static str> {
        const REFUSED: &str = "550 not available";
        let path = session.absolute(argument);
        let entries = self.entries.lock().unwrap();
        match (command, entries.get(&path)) {
            ("LIST", Some(None)) => Ok(entries
                .iter()
                .filter(|(child, _)| *child != "/" && parent(child) == path)
                .map(|(child, content)| {
                    let (kind, size) = content.as_ref().map_or(('d', 0), |bytes| ('-', bytes.len()));
                    let name = child.rsplit('/').next().unwrap();
                    format!("{kind}rw-r--r-- 1 nas nas {size} Jan 01 2024 {name}\r\n")
                })
                .collect::<String>()
                .into_bytes()),
            ("RETR", Some(Some(bytes))) => Ok(bytes[session.offset.min(bytes.len())..].to_vec()),
            ("APPE", None | Some(Some(_))) if !self.read_only && entries.contains_key(parent(&path)) => Ok(Vec::new()),
            _ => Err(REFUSED),
        }
    }

    fn reply(&self, session: &mut Session, command: &str, argument: &str) -> &'static str {
        match command {
            "USER" => {
                session.user = argument.to_string();
                return "331 password, please";
            }
            "PASS" => {
                session.signed_in = session.user == "anonymous" || (session.user == "nas" && argument == PASSWORD);
                return if session.signed_in { "230 welcome" } else { "530 no" };
            }
            "AUTH" => return "502 no TLS here",
            _ if !session.signed_in => return "530 sign in first",
            _ => {}
        }
        let path = session.absolute(argument);
        let mut entries = self.entries.lock().unwrap();
        match command {
            "NOOP" | "TYPE" => "200 ok",
            "CWD" if entries.get(&path) == Some(&None) => {
                session.folder = path;
                "250 ok"
            }
            "MKD" if !self.read_only && !entries.contains_key(&path) && entries.contains_key(parent(&path)) => {
                entries.insert(path, None);
                "257 created"
            }
            "REST" => {
                session.offset = argument.parse().unwrap();
                "350 ok"
            }
            "RNFR" if entries.contains_key(&path) => {
                session.renaming = path;
                "350 to what?"
            }
            "RNTO" if !(self.refuses_overwrite && entries.contains_key(&path)) => {
                let content = entries.remove(&session.renaming).expect("RNFR comes first");
                entries.insert(path, content);
                "250 renamed"
            }
            "DELE" if entries.get(&path).is_some_and(Option::is_some) => {
                entries.remove(&path);
                "250 deleted"
            }
            "CWD" | "MKD" | "RNFR" | "RNTO" | "DELE" => "550 not available",
            _ => "502 not implemented",
        }
    }
}

#[derive(Default)]
struct Session {
    user: String,
    signed_in: bool,
    folder: String,
    data: Option<TcpListener>,
    offset: usize,
    renaming: String,
}

impl Session {
    fn absolute(&self, path: &str) -> String {
        let path = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("{}/{path}", self.folder.trim_end_matches('/'))
        };
        match path.trim_end_matches('/') {
            "" => "/".to_string(),
            path => path.to_string(),
        }
    }
}

fn parent(path: &str) -> &str {
    match path.rsplit_once('/') {
        Some(("", _)) | None => "/",
        Some((parent, _)) => parent,
    }
}

fn connection(port: u16) -> Value {
    json!({
        "kind": "ftp", "name": "NAS", "host": "127.0.0.1", "port": port, "tls": false,
        "root": "/srv/kho chung", "username": "nas", "password": PASSWORD, "timeout_secs": 10,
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
    response.assert_created();
    let id = response.json()["data"]["disk"]["id"].as_u64().expect("disk id");
    Ok(StorageDisk::find(id).await?.expect("disk"))
}

fn message(response: &TestResponse) -> String {
    response.json()["message"].as_str().unwrap_or_default().to_string()
}

#[laravel::test]
async fn an_admin_connects_an_ftp_disk_and_the_password_stays_secret(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let port = Nas::new().serve().await;

    let response = create(&app, &admin, connection(port)).await;

    let stored = created_disk(&response).await?;
    assert_eq!(response.json()["data"]["disk"]["driver"], "ftp");
    assert!(!response.json().to_string().contains(PASSWORD));
    assert!(
        !stored.config.to_string().contains(PASSWORD),
        "the password is stored encrypted"
    );
    Ok(())
}

#[laravel::test]
async fn a_disk_without_an_account_signs_in_as_anonymous(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas::new();
    let mut body = connection(nas.serve().await);
    body["username"] = Value::Null;
    body["password"] = Value::Null;

    created_disk(&create(&app, &admin, body).await).await?;

    assert!(nas.received("USER anonymous"));
    Ok(())
}

#[laravel::test]
async fn ftps_is_the_default_and_never_falls_back_to_clear_text(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas::new();
    let mut body = connection(nas.serve().await);
    body["tls"] = Value::Null;

    create(&app, &admin, body).await.assert_bad_request();

    assert!(nas.received("AUTH TLS"));
    assert!(!nas.received(&format!("PASS {PASSWORD}")));
    Ok(())
}

#[laravel::test]
async fn bad_connection_details_are_rejected(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas::new();
    let port = nas.serve().await;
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

    let read_only = Nas {
        read_only: true,
        ..Nas::new()
    };
    let mut body = connection(read_only.serve().await);
    body["root"] = Value::Null;
    let no_write = create(&app, &admin, body).await;
    no_write.assert_bad_request();
    assert!(message(&no_write).contains("quyền ghi"), "{}", message(&no_write));

    for (field, value) in [
        ("host", Value::Null),
        ("host", json!("ftp://127.0.0.1")),
        ("username", Value::Null),
        ("timeout_secs", json!(0)),
        ("root", json!("/kho\r\nDELE /x")),
        ("username", json!("nas\r\nDELE /x")),
        ("password", json!("p\nDELE /x")),
    ] {
        create(&app, &admin, with(field, value)).await.assert_bad_request();
    }
    assert!(!nas.received("DELE /x"));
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

    let sent = format!("/srv/kho chung/{path}");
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
    assert!(nas.files().is_empty(), "{:?}", nas.files());
    Ok(())
}

#[laravel::test]
async fn a_file_is_replaced_even_when_the_server_refuses_to_rename_over_it(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas {
        refuses_overwrite: true,
        ..Nas::new()
    };
    let port = nas.serve().await;
    let disk = created_disk(&create(&app, &admin, connection(port)).await).await?;
    let handle = disk_registry::open_disk(&disk)
        .await
        .map_err(StorageError::into_laravel)?;

    for content in ["old", "new"] {
        handle
            .put("files/a.txt", Bytes::from_static(content.as_bytes()))
            .await?;
        let report = remote_disk::sync_due().await?;
        assert_eq!(report.failed, 0);
    }

    assert_eq!(nas.files(), ["/srv/kho chung/files/a.txt"], "no temporary file is left");
    assert_eq!(nas.file("/srv/kho chung/files/a.txt").as_deref(), Some(&b"new"[..]));
    Ok(())
}

#[laravel::test]
async fn a_file_name_with_a_line_break_never_reaches_the_server(app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    let admin = admin().await?;
    let nas = Nas::new();
    let port = nas.serve().await;
    let disk = created_disk(&create(&app, &admin, connection(port)).await).await?;
    let handle = disk_registry::open_disk(&disk)
        .await
        .map_err(StorageError::into_laravel)?;

    let path = "files/a\r\nDELE /x";
    assert!(handle.exists(path).await.is_err());
    assert!(handle.delete(path).await.is_err());
    remote_disk::sync_due().await?;

    assert!(!nas.received("DELE /x"));
    Ok(())
}
