//! Property test: restoring a File_Version round-trips content by hash
//! (Requirements 7.4, 7.8).
//!
//! Runs the real `FileVersionService` against an in-process SQLite database
//! migrated with the application's migrations (same approach as
//! `share_link_invalid_prop.rs`). Postgres is not used. The local disk root is
//! not configurable through the environment, so every object path carries a
//! per-case random prefix and is removed at the end of the case.
//!
//! Each case creates a file, overwrites it 1..=6 times (each overwrite stores
//! the previous content as a version), then restores a random version. It
//! checks that:
//! - the content that was live before the restore is stored as a new version
//!   (next version number) whose recorded hash and stored bytes match it;
//! - the live content afterwards hashes to the `content_hash` recorded on the
//!   restored version, and `files.size` equals its length;
//! - the restored version still exists, unchanged.

use app::models::File;
use app::services::file_versions::{FileVersionService, hash_content};
use app::services::storage as storage_service;
use laravel::db;
use laravel::storage;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
/// Large enough that retention never prunes the version under test.
const LIMIT: usize = 20;

#[derive(Debug, Clone)]
struct Case {
    /// Initial content followed by one entry per overwrite (at least one).
    contents: Vec<Vec<u8>>,
    /// Picks the version to restore: `pick % versions`.
    pick: usize,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop::collection::vec(prop::collection::vec(any::<u8>(), 0..256), 2..=7),
        any::<usize>(),
    )
        .prop_map(|(contents, pick)| Case { contents, pick })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/file-version-restore");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "file-version-restore-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<u64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Ver', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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
    let size = size.to_string();
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'file', {size}, {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id"))
}

async fn live_bytes(path: &str) -> Result<Vec<u8>, String> {
    storage_service::read_object(path)
        .await
        .map(|b| b.to_vec())
        .map_err(|err| format!("read {path}: {err:?}"))
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let tag = uuid::Uuid::new_v4();
    let user_id = insert_user().await.map_err(e)?;
    let folder = insert_folder(&format!("restore-{tag}")).await.map_err(e)?;
    let live_path = format!("files/restore-prop-{tag}");
    storage::put(&live_path, c.contents[0].clone()).await.map_err(e)?;
    let file_id = insert_file(&format!("file-{tag}"), &live_path, c.contents[0].len(), folder, user_id)
        .await
        .map_err(e)?;

    let result = run_case(c, file_id, user_id, &live_path).await;

    // Best-effort cleanup of every object the case created.
    let mut paths = vec![live_path];
    if let Ok(versions) = FileVersionService::list(file_id).await {
        paths.extend(versions.into_iter().filter_map(|v| v.storage_path));
    }
    FileVersionService::delete_objects(&paths).await;
    result
}

async fn run_case(c: &Case, file_id: u64, user_id: u64, live_path: &str) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let ve = |err: app::services::file_versions::VersionError| format!("{err:?}");

    // Overwrite once per extra content: version j holds contents[j - 1].
    for content in &c.contents[1..] {
        let file = File::find_alive(file_id).await.map_err(e)?.ok_or("file vanished")?;
        FileVersionService::replace(&file, content.clone().into(), user_id, LIMIT)
            .await
            .map_err(ve)?;
    }
    let version_count = c.contents.len() - 1;
    let target_number = (c.pick % version_count) as i64 + 1;
    let target_content = &c.contents[target_number as usize - 1];
    let current_content = c.contents.last().expect("contents");

    let before = FileVersionService::list(file_id).await.map_err(e)?;
    let target_before = before
        .iter()
        .find(|v| v.version_number == target_number)
        .cloned()
        .ok_or("target version missing before restore")?;
    if target_before.content_hash != hash_content(target_content) {
        return Err("setup: recorded hash does not match the version content".into());
    }
    if live_bytes(live_path).await? != *current_content {
        return Err("setup: live content is not the last overwrite".into());
    }

    let file = File::find_alive(file_id).await.map_err(e)?.ok_or("file vanished")?;
    let restored = FileVersionService::restore(&file, target_number, user_id, LIMIT)
        .await
        .map_err(ve)?;

    // (1) Previous live content became a new version.
    let after = FileVersionService::list(file_id).await.map_err(e)?;
    let newest = after.first().ok_or("no versions after restore")?;
    let expected_number = before.first().map(|v| v.version_number).unwrap_or(0) + 1;
    if newest.version_number != expected_number {
        return Err(format!(
            "newest version is {}, expected {expected_number}",
            newest.version_number
        ));
    }
    if newest.content_hash != hash_content(current_content) {
        return Err("new version hash differs from the pre-restore live content".into());
    }
    if newest.size != current_content.len().to_string() {
        return Err(format!("new version size {} != {}", newest.size, current_content.len()));
    }
    let stored = FileVersionService::content(None, newest).await.map_err(ve)?;
    if hash_content(&stored) != newest.content_hash {
        return Err("stored bytes of the new version do not match its hash".into());
    }

    // (2) Live content now hashes to the restored version's recorded hash.
    let live_after = live_bytes(live_path).await?;
    if hash_content(&live_after) != target_before.content_hash {
        return Err("live content hash != restored version content_hash".into());
    }
    if restored.size != target_content.len().to_string() {
        return Err(format!("files.size {} != {}", restored.size, target_content.len()));
    }

    // (3) The restored version is still present and unchanged.
    let target_after = after
        .iter()
        .find(|v| v.version_number == target_number)
        .ok_or("restored version no longer exists")?;
    if target_after != &target_before {
        return Err("restored version row changed".into());
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 13: Restoring a version round-trips content by hash
#[test]
fn restoring_a_version_round_trips_content_by_hash() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
