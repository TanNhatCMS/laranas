//! Property test: permanent file deletion removes all versions (Requirement 7.7).
//!
//! Same approach as `file_version_retention_prop.rs`: in-process SQLite with the
//! application's migrations and a faked `local` disk. Each case creates a file,
//! overwrites it `versions` times via `FileVersionService::replace`, then runs the
//! permanent-delete sequence used by the handlers (`detach_all` inside a
//! transaction together with `force_delete`, then `delete_objects`). Afterwards
//! no `file_versions` row remains, every blob's `ref_count` still equals its
//! `version_chunks` rows (chunks shared with another file keep their reference)
//! and another file's versions are untouched.

use app::models::File;
use app::services::file_versions::{FileVersion, FileVersionService};
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    versions: usize,
    limit: usize,
    seeds: Vec<u8>,
}

fn case() -> impl Strategy<Value = Case> {
    (1usize..=5, 1usize..=6).prop_flat_map(|(versions, limit)| {
        proptest::collection::vec(any::<u8>(), versions + 1).prop_map(move |seeds| Case { versions, limit, seeds })
    })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/file-version-delete");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "file-version-delete-test-secret-0123456789"),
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

async fn insert_file(name: &str, path: &str, size: i64, folder_id: u64, user_id: u64) -> laravel::Result<u64> {
    let size_text = size.to_string();
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'file', {size_text}, {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id"))
}

fn content(seed: u8, index: usize) -> Vec<u8> {
    let mut bytes = vec![seed; 1 + (seed as usize % 7)];
    bytes.extend_from_slice(format!("#{index}").as_bytes());
    bytes
}

/// Creates a file and overwrites it `versions` times; returns its id.
async fn make_file(c: &Case, user_id: u64, folder: u64) -> Result<u64, String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let unique = uuid::Uuid::new_v4();
    let live_path = format!("files/{unique}.bin");
    let initial = content(c.seeds[0], 0);
    storage::put(&live_path, Bytes::from(initial.clone()))
        .await
        .map_err(e)?;
    let file_id = insert_file(
        &format!("file-{unique}"),
        &live_path,
        initial.len() as i64,
        folder,
        user_id,
    )
    .await
    .map_err(e)?;
    for n in 1..=c.versions {
        let file = File::find_alive(file_id).await.map_err(e)?.ok_or("file vanished")?;
        FileVersionService::replace(&file, Bytes::from(content(c.seeds[n], n)), user_id, c.limit)
            .await
            .map_err(|err| format!("replace #{n}: {err:?}"))?;
    }
    Ok(file_id)
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let folder = insert_folder(&format!("f-{}", uuid::Uuid::new_v4())).await.map_err(e)?;
    let target = make_file(c, user_id, folder).await?;
    let other = make_file(c, user_id, folder).await?;

    let target_before = FileVersionService::list(target).await.map_err(e)?;
    let other_before = FileVersionService::list(other).await.map_err(e)?;
    if target_before.is_empty() {
        return Err("expected at least one version before delete".into());
    }
    for v in &target_before {
        readable(v).await?;
    }

    // Permanent-delete sequence, as in the files handler.
    let file = File::find_alive(target).await.map_err(e)?.ok_or("file vanished")?;
    let paths = db::transaction(async |_tx| {
        let paths = FileVersionService::detach_all(file.id).await?;
        file.force_delete().await?;
        Ok(paths)
    })
    .await
    .map_err(e)?;
    FileVersionService::delete_objects(&paths).await;

    // Versions live in the chunk store: there is no per-version object to delete.
    if !paths.is_empty() {
        return Err(format!("detach_all returned object paths {paths:?}"));
    }
    let rows = db::query!("SELECT COUNT(*) FROM file_versions WHERE file_id = {target}")
        .scalar::<i64>()
        .await
        .map_err(e)?
        .unwrap_or(0);
    if rows != 0 {
        return Err(format!("{rows} version rows remain"));
    }
    let chunk_rows = db::query!(
        "SELECT COUNT(*) FROM version_chunks c JOIN file_versions v ON v.id = c.file_version_id \
         WHERE v.file_id = {target}"
    )
    .scalar::<i64>()
    .await
    .map_err(e)?
    .unwrap_or(0);
    if chunk_rows != 0 {
        return Err(format!("{chunk_rows} manifest rows remain"));
    }
    let drifted = db::query!(
        "SELECT COUNT(*) FROM blobs b WHERE b.ref_count <> \
         (SELECT COUNT(*) FROM version_chunks c WHERE c.chunk_hash = b.hash) \
         OR (b.ref_count = 0) <> (b.orphaned_at IS NOT NULL)"
    )
    .scalar::<i64>()
    .await
    .map_err(e)?
    .unwrap_or(0);
    if drifted != 0 {
        return Err(format!(
            "{drifted} blobs have a ref_count that does not match their manifests"
        ));
    }

    // Other files are unaffected.
    let other_after = FileVersionService::list(other).await.map_err(e)?;
    if other_after.len() != other_before.len() {
        return Err("another file's versions changed".into());
    }
    for v in &other_after {
        readable(v).await?;
    }
    Ok(())
}

async fn readable(version: &FileVersion) -> Result<(), String> {
    FileVersionService::content(None, version)
        .await
        .map(|_| ())
        .map_err(|err| format!("version {} is not readable: {err:?}", version.version_number))
}

// Feature: laranas-drive-parity, Property 16: Permanent file deletion removes all versions
#[test]
fn permanent_file_deletion_removes_all_versions() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let _disk = storage::fake("local").expect("fake local disk");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
