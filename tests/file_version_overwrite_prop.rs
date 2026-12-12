//! Property test: overwriting a file preserves its prior content as a version
//! (Requirements 7.1, 7.2).
//!
//! Runs the real `FileVersionService::replace` against an in-process SQLite
//! database migrated with the application's migrations and a fake local disk
//! (`storage::fake`, a temp root), the same approach as
//! `share_link_invalid_prop.rs`. Postgres is not used.
//!
//! Each case creates a file with random content, then replaces it one to four
//! times with random content. After every replace the newest File_Version must
//! hold exactly the content the file had immediately before, with a matching
//! file id, size, SHA-256 hash, creator and creation time, while the live
//! object and `files.size` hold the new content.

use app::models::File;
use app::services::file_versions::{FileVersionService, hash_content};
use laravel::db;
use laravel::storage::{self, Bytes};
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
/// Large enough that retention never prunes inside a case (max 4 replaces).
const LIMIT: usize = 20;

#[derive(Debug, Clone)]
struct Case {
    initial: Vec<u8>,
    replacements: Vec<Vec<u8>>,
}

fn content() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        1 => Just(Vec::new()),
        6 => proptest::collection::vec(any::<u8>(), 1..2048),
    ]
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = (content(), proptest::collection::vec(content(), 1..5))
        .prop_map(|(initial, replacements)| Case { initial, replacements });
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/file-version-overwrite");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "file-version-overwrite-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user(prefix: &str) -> laravel::Result<u64> {
    let username = format!("{prefix}-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Version', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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
         VALUES ({name}, {path}, 'file', {size_text}, {folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("file id"))
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let owner = insert_user("owner").await.map_err(e)?;
    let actor = insert_user("actor").await.map_err(e)?;
    let unique = uuid::Uuid::new_v4();
    let folder = insert_folder(&format!("folder-{unique}")).await.map_err(e)?;
    let path = format!("files/{unique}.bin");
    storage::put(&path, Bytes::from(c.initial.clone())).await.map_err(e)?;
    let file_id = insert_file(&format!("file-{unique}"), &path, c.initial.len(), folder, owner)
        .await
        .map_err(e)?;

    let mut prior = c.initial.clone();
    let mut expected_versions = 0usize;
    for (n, next) in c.replacements.iter().enumerate() {
        let file = File::find_alive(file_id).await.map_err(e)?.ok_or("file vanished")?;
        let before: Timestamp = laravel::now().into();
        FileVersionService::replace(&file, Bytes::from(next.clone()), actor, LIMIT)
            .await
            .map_err(|err| format!("replace {n}: {err:?}"))?;
        let after: Timestamp = laravel::now().into();
        expected_versions += 1;

        let versions = FileVersionService::list(file_id).await.map_err(e)?;
        if versions.len() != expected_versions {
            return Err(format!(
                "replace {n}: {} versions, expected {expected_versions}",
                versions.len()
            ));
        }
        let version = &versions[0]; // newest first
        if version.file_id != file_id {
            return Err(format!("replace {n}: version file_id {} != {file_id}", version.file_id));
        }
        if version.version_number != expected_versions as i64 {
            return Err(format!("replace {n}: version_number {}", version.version_number));
        }
        if !version.chunked || version.storage_path.is_some() {
            return Err(format!("replace {n}: version is not stored as chunks"));
        }
        let stored = FileVersionService::content(None, version)
            .await
            .map_err(|err| format!("replace {n}: {err:?}"))?;
        if stored.as_ref() != prior.as_slice() {
            return Err(format!(
                "replace {n}: version content differs from the pre-replace content"
            ));
        }
        if version.size != prior.len().to_string() {
            return Err(format!("replace {n}: version size {} != {}", version.size, prior.len()));
        }
        if version.content_hash != hash_content(&prior) {
            return Err(format!("replace {n}: content_hash does not match prior content"));
        }
        if version.created_by != actor {
            return Err(format!("replace {n}: created_by {} != {actor}", version.created_by));
        }
        let created = version.created_at.as_second();
        if created < before.as_second() - 2 || created > after.as_second() + 2 {
            return Err(format!(
                "replace {n}: created_at {created} outside [{}, {}]",
                before.as_second(),
                after.as_second()
            ));
        }

        // The live file now holds the new content and size.
        let live = storage::get(&path).await.map_err(e)?;
        if live.as_ref() != next.as_slice() {
            return Err(format!("replace {n}: live object does not hold the new content"));
        }
        let fresh = File::find_alive(file_id).await.map_err(e)?.ok_or("file vanished")?;
        if fresh.size != next.len().to_string() {
            return Err(format!("replace {n}: files.size {} != {}", fresh.size, next.len()));
        }
        prior = next.clone();
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 11: Overwriting a file preserves its prior content as a version
#[test]
fn overwriting_a_file_preserves_its_prior_content_as_a_version() {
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
                    panic!(
                        "case {n} failed: {message}\ninitial len {}, replacement lens {:?}",
                        c.initial.len(),
                        c.replacements.iter().map(Vec::len).collect::<Vec<_>>()
                    );
                }
            }
        }));
}
