//! Property test: thumbnail failures degrade without blocking upload (Req 10.3).
//!
//! Runs the real `ThumbnailService::generate` / `load_or_placeholder` against
//! an in-process SQLite database migrated with the application's migrations
//! and a fake local disk (`storage::fake`), the same approach as
//! `file_version_overwrite_prop.rs`. Postgres is not used.
//!
//! Each case stores an image-typed file whose source cannot be thumbnailed:
//! corrupt bytes, empty content, text, a truncated PNG, a missing source
//! object, or an unsupported (SVG) path. Then:
//! - `generate` reports the failure as an error (the job logs it / records it
//!   in `failed_jobs`), except for SVG, which is skipped with `Ok`;
//! - no thumbnail object or `thumbnail` media row is written;
//! - `load_or_placeholder` still answers with a type-icon SVG placeholder;
//! - the file record and its source object are unchanged (upload intact).

use app::models::{File, THUMBNAIL_COLLECTION};
use app::services::thumbnails::{ThumbnailService, thumbnail_path};
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
enum Source {
    Random(Vec<u8>),
    Empty,
    Text(String),
    TruncatedPng(usize),
    Missing,
    Svg(Vec<u8>),
}

fn source() -> impl Strategy<Value = Source> {
    prop_oneof![
        proptest::collection::vec(any::<u8>(), 1..1024).prop_map(Source::Random),
        Just(Source::Empty),
        "[a-z ]{1,64}".prop_map(Source::Text),
        (0usize..30).prop_map(Source::TruncatedPng),
        Just(Source::Missing),
        proptest::collection::vec(any::<u8>(), 0..256).prop_map(Source::Svg),
    ]
}

fn cases() -> Vec<Source> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = source();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/thumbnail-failure");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "thumbnail-failure-test-secret-0123456789"),
        ])
        .create()
}

fn valid_png() -> Vec<u8> {
    let img = image::DynamicImage::new_rgb8(64, 48);
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

async fn insert_user() -> laravel::Result<u64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Thumb', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id"))
}

async fn insert_folder(name: &str) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("folder id"))
}

async fn insert_file(name: &str, path: &str, size: usize, folder_id: u64, user_id: u64) -> laravel::Result<u64> {
    let size_text = size.to_string();
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'image', {size_text}, {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id"))
}

async fn check_case(c: &Source) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let unique = uuid::Uuid::new_v4();
    let owner = insert_user().await.map_err(e)?;
    let folder = insert_folder(&format!("folder-{unique}")).await.map_err(e)?;

    let (path, content, is_svg): (String, Option<Vec<u8>>, bool) = match c {
        Source::Random(b) => (format!("files/{unique}.png"), Some(b.clone()), false),
        Source::Empty => (format!("files/{unique}.png"), Some(Vec::new()), false),
        Source::Text(t) => (format!("files/{unique}.jpg"), Some(t.clone().into_bytes()), false),
        Source::TruncatedPng(n) => (format!("files/{unique}.png"), Some(valid_png()[..*n].to_vec()), false),
        Source::Missing => (format!("files/{unique}.png"), None, false),
        Source::Svg(b) => (format!("files/{unique}.svg"), Some(b.clone()), true),
    };
    if let Some(bytes) = &content {
        storage::put(&path, Bytes::from(bytes.clone())).await.map_err(e)?;
    }
    let size = content.as_ref().map_or(0, Vec::len);
    let file_id = insert_file(&format!("file-{unique}"), &path, size, folder, owner)
        .await
        .map_err(e)?;

    let result = ThumbnailService::generate(file_id).await;
    if is_svg {
        if result.is_err() {
            return Err(format!("svg source should be skipped with Ok, got {result:?}"));
        }
    } else if result.is_err() {
        // expected: the failure is surfaced so the job logs it
    } else {
        return Err(format!("generation unexpectedly succeeded for {c:?}"));
    }

    // No thumbnail object was produced.
    if storage::get(&thumbnail_path(file_id)).await.is_ok() {
        return Err("a thumbnail object exists after a failed generation".into());
    }
    let library = laravel::resolve::<spatie_medialibrary::MediaLibrary>()
        .await
        .map_err(e)?;
    let owner = File::media_owner_for(file_id).map_err(|err| err.to_string())?;
    if library
        .has_media(&owner, THUMBNAIL_COLLECTION)
        .await
        .map_err(|err| err.to_string())?
    {
        return Err("a thumbnail media row exists after a failed generation".into());
    }

    // The upload record is intact.
    let file = File::find_alive(file_id)
        .await
        .map_err(e)?
        .ok_or("file record vanished after failed generation")?;
    if file.path.as_deref() != Some(path.as_str()) || file.file_type != "image" || file.size != size.to_string() {
        return Err(format!("file record changed: {file:?}"));
    }
    match &content {
        Some(bytes) => {
            let stored = storage::get(&path).await.map_err(e)?;
            if stored.as_ref() != bytes.as_slice() {
                return Err("source object changed after failed generation".into());
            }
        }
        None => {
            if storage::get(&path).await.is_ok() {
                return Err("missing source object appeared".into());
            }
        }
    }

    // A type-icon placeholder is returned in place of the thumbnail.
    let image = ThumbnailService::load_or_placeholder(&file).await;
    if !image.placeholder || image.content_type != "image/svg+xml" {
        return Err(format!(
            "expected placeholder svg, got placeholder={} type={}",
            image.placeholder, image.content_type
        ));
    }
    let svg = String::from_utf8(image.bytes).map_err(|err| err.to_string())?;
    if !svg.starts_with("<svg") || !svg.contains(">IMG<") {
        return Err(format!("placeholder is not the image type icon: {svg}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 30: Thumbnail failures degrade without blocking upload
#[test]
fn thumbnail_failures_degrade_without_blocking_upload() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let _disk = storage::fake("local").expect("fake disk");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(c).await {
                    panic!("case {n} failed: {message}\ncase: {c:?}");
                }
            }
        }));
}
