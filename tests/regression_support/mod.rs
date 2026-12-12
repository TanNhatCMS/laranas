//! Shared helpers for the task 15.1 regression tests (`regression_routes.rs`,
//! `regression_new_routes.rs`). Not a test target itself.
//!
//! Every scenario runs on its own in-process SQLite database migrated with the
//! application's migrations and a faked `local` disk (Postgres is not used),
//! the same approach as `share_link_manage_auth_prop.rs`.
#![allow(dead_code)]

use app::models::{Folder, User};
use app::services::permissions;
use laravel::Application;
use laravel::db;
use laravel::model::create;
use laravel::testing::MakesHttpRequests;
use serde_json::{Value, json};

pub const JWT_SECRET: &str = "regression-test-secret-0123456789abcdef";

pub fn application(tag: &str) -> Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/regression-{tag}"));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", JWT_SECRET),
            ("SEARCH_CONTENT_INDEX", "true"),
        ])
        .create()
}

/// Runs `body` inside the application scope on a fresh SQLite database and a
/// faked `local` storage disk.
pub fn run<F>(tag: &str, body: F)
where
    F: AsyncFnOnce(Application) + 'static,
{
    let app = application(tag);
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        // Boxed: in debug builds the test future is large enough to overflow the
        // 2 MB test thread stack on Windows when it sits on the stack.
        .block_on(Box::pin(app.scope(async move || {
            let _disk = laravel::storage::fake("local").expect("fake local disk");
            Box::pin(body(handle)).await;
        })));
}

pub async fn make_user(username: &str) -> User {
    create!(User {
        name: format!("Name {username}"),
        username: username.to_string(),
        password: "password".to_string(),
    })
    .await
    .expect("create user")
}

pub async fn make_admin(username: &str) -> User {
    let user = make_user(username).await;
    permissions::assign_role(user.id, "admin").await.expect("assign admin");
    user
}

/// Root folder with the author roles initialised (like `activity_logging_prop`).
pub async fn make_root(name: &str) -> u64 {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .expect("insert folder");
    let id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await
        .expect("select folder")
        .expect("folder id");
    Folder::find_alive(id)
        .await
        .expect("find folder")
        .expect("folder")
        .init_authored_folder()
        .await
        .expect("init folder");
    id
}

/// POST as `actor` (session bypass via `acting_as`); returns `(status, body)`.
pub async fn post(app: &Application, uri: &str, actor: &User, body: Value) -> (u16, Value) {
    let response = app.post(uri).acting_as(actor).json(body).await;
    (response.status().as_u16(), response.json())
}

/// Tiny valid PNG (bytes) so MIME sniffing and thumbnail generation work.
pub fn png_bytes(seed: u8) -> Vec<u8> {
    let mut img = image::RgbaImage::new(2, 2);
    for pixel in img.pixels_mut() {
        *pixel = image::Rgba([seed, 10, 20, 255]);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode png");
    out.into_inner()
}

/// Uploads one PNG through the chunked upload routes; returns the file id.
pub async fn upload_png(app: &Application, actor: &User, folder_id: u64, name: &str, seed: u8) -> u64 {
    let bytes = png_bytes(seed);
    let size = bytes.len();
    let (status, init) = post(
        app,
        "/api/v1/upload/init",
        actor,
        json!({ "folder_id": folder_id, "file_name": name, "size": size }),
    )
    .await;
    assert_eq!(status, 200, "upload init: {init}");
    let session = init["data"]["session_id"].as_u64().expect("session id");
    let part = app
        .post(format!("/api/v1/upload/part?session_id={session}&index=0"))
        .acting_as(actor)
        .header("content-type", "application/octet-stream")
        .body(bytes)
        .await;
    assert_eq!(part.status().as_u16(), 200, "upload part: {}", part.text());
    let (status, done) = post(app, "/api/v1/upload/complete", actor, json!({ "session_id": session })).await;
    assert_eq!(status, 200, "upload complete: {done}");
    done["data"]["file"]["id"].as_u64().expect("file id")
}

pub fn keys(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value
        .as_object()
        .unwrap_or_else(|| panic!("expected an object, got {value}"))
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

pub fn assert_keys(value: &Value, expected: &[&str]) {
    let mut expected: Vec<String> = expected.iter().map(|k| k.to_string()).collect();
    expected.sort();
    assert_eq!(keys(value), expected, "unexpected key set in {value}");
}
