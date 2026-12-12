//! Property test: version retention enforces the configured limit (Requirement 7.3).
//!
//! Runs the real `FileVersionService::replace` against an in-process SQLite
//! database migrated with the application's migrations and a faked `local`
//! storage disk (in-memory / temp), the same approach as
//! `share_link_invalid_prop.rs`. Postgres is not used.
//!
//! Each case creates a file with initial content, then overwrites it
//! `limit + extra` times with a configured `limit` of 1..=6. After every
//! overwrite:
//! - at most `limit` versions remain;
//! - the remaining versions are exactly the newest `min(n, limit)` numbers;
//! - the remaining versions still read back to their recorded hash, and every
//!   blob's `ref_count` equals its `version_chunks` rows (pruned versions gave
//!   their chunk references back).

use app::models::File;
use app::services::file_versions::{FileVersionService, hash_content};
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    limit: usize,
    /// Overwrites beyond the limit (so retention must trim at least one).
    extra: usize,
    /// Content seeds; the initial content plus one per overwrite are derived from these.
    seeds: Vec<u8>,
}

fn case() -> impl Strategy<Value = Case> {
    (1usize..=6, 1usize..=4).prop_flat_map(|(limit, extra)| {
        proptest::collection::vec(any::<u8>(), limit + extra + 1).prop_map(move |seeds| Case { limit, extra, seeds })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/file-version-retention");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "file-version-retention-test-secret-0123456789"),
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
    // Distinct per overwrite so versions are distinguishable.
    let mut bytes = vec![seed; 1 + (seed as usize % 7)];
    bytes.extend_from_slice(format!("#{index}").as_bytes());
    bytes
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let unique = uuid::Uuid::new_v4();
    let folder = insert_folder(&format!("f-{unique}")).await.map_err(e)?;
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

    let total = c.limit + c.extra;
    for n in 1..=total {
        let file = File::find_alive(file_id).await.map_err(e)?.ok_or("file vanished")?;
        let next = content(c.seeds[n], n);
        FileVersionService::replace(&file, Bytes::from(next), user_id, c.limit)
            .await
            .map_err(|err| format!("replace #{n}: {err:?}"))?;

        // Version numbers 1..=n were created; the newest min(n, limit) must remain.
        let kept = n.min(c.limit);
        let oldest_kept = (n - kept + 1) as i64;
        let versions = FileVersionService::list(file_id).await.map_err(e)?;
        let remaining: Vec<i64> = versions.iter().map(|v| v.version_number).collect();
        let expected: Vec<i64> = (oldest_kept..=n as i64).rev().collect();
        if remaining.len() > c.limit {
            return Err(format!(
                "after #{n}: {} versions exceed limit {}",
                remaining.len(),
                c.limit
            ));
        }
        if remaining != expected {
            return Err(format!("after #{n}: remaining {remaining:?}, expected {expected:?}"));
        }
        for version in &versions {
            let stored = FileVersionService::content(None, version)
                .await
                .map_err(|err| format!("after #{n}: version {}: {err:?}", version.version_number))?;
            if hash_content(&stored) != version.content_hash {
                return Err(format!(
                    "after #{n}: version {} content changed",
                    version.version_number
                ));
            }
        }
        let drifted = db::query!(
            "SELECT COUNT(*) FROM blobs b WHERE b.ref_count <> \
             (SELECT COUNT(*) FROM version_chunks c WHERE c.chunk_hash = b.hash)"
        )
        .scalar::<i64>()
        .await
        .map_err(e)?
        .unwrap_or(0);
        if drifted != 0 {
            return Err(format!("after #{n}: {drifted} blobs have a drifted ref_count"));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 12: Version retention enforces the configured limit
#[test]
fn version_retention_enforces_the_configured_limit() {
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
