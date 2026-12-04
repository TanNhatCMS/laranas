//! Property test: re-sending a part replaces rather than duplicates it
//! (Requirements 11.2, 11.10).
//!
//! Runs the real `UploadSessionService::put_part` against an in-process SQLite
//! database migrated with the application's migrations and a faked `local`
//! storage disk, the same approach as `file_version_retention_prop.rs`.
//! Postgres is not used.
//!
//! Each case creates a session (small part size, inserted directly so parts
//! stay tiny) and sends a random sequence of part uploads, with repeated
//! indexes carrying different content. After every send:
//! - exactly one `upload_session_parts` row exists for that index;
//! - there is one row per distinct index sent so far, no more;
//! - the stored object at the fixed path holds the most recently sent content;
//! - `status` reports each received index exactly once.

use app::services::upload_sessions::{UploadSessionService, expected_part_size, part_count, part_storage_path};
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    part_size: i64,
    parts: i64,
    /// Size of the final part, in 1..=part_size.
    tail: i64,
    /// (raw index, seed); the index is reduced modulo `parts`.
    sends: Vec<(usize, u8)>,
}

fn case() -> impl Strategy<Value = Case> {
    (1i64..=8, 1i64..=4).prop_flat_map(|(part_size, parts)| {
        (
            1i64..=part_size,
            proptest::collection::vec((0usize..64, any::<u8>()), 2..=14),
        )
            .prop_map(move |(tail, sends)| Case {
                part_size,
                parts,
                tail,
                sends,
            })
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/upload-part-replace");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "upload-part-replace-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<i64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Up', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id"))
}

async fn insert_folder(name: &str) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id"))
}

async fn insert_session(
    user_id: i64,
    folder_id: i64,
    name: &str,
    declared: i64,
    part_size: i64,
) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO upload_sessions (user_id, folder_id, file_name, declared_size, part_size, status, \
         last_activity_at, created_at, updated_at) \
         VALUES ({user_id}, {folder_id}, {name}, {declared}, {part_size}, 'in_progress', \
         CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM upload_sessions WHERE file_name = {name}")
        .scalar::<i64>()
        .await?
        .expect("session id"))
}

async fn row_count(session_id: i64, index: Option<i64>) -> laravel::Result<i64> {
    let count = match index {
        Some(index) => {
            db::query!(
                "SELECT COUNT(*) FROM upload_session_parts \
                 WHERE upload_session_id = {session_id} AND part_index = {index}"
            )
            .scalar::<i64>()
            .await?
        }
        None => {
            db::query!("SELECT COUNT(*) FROM upload_session_parts WHERE upload_session_id = {session_id}")
                .scalar::<i64>()
                .await?
        }
    };
    Ok(count.unwrap_or(0))
}

fn content(seed: u8, send: usize, len: i64) -> Vec<u8> {
    // Differs between sends even with the same seed.
    (0..len as usize)
        .map(|i| seed.wrapping_add((send * 31 + i) as u8))
        .collect()
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let unique = uuid::Uuid::new_v4();
    let folder = insert_folder(&format!("f-{unique}")).await.map_err(e)?;
    let declared = c.part_size * (c.parts - 1) + c.tail;
    let session_id = insert_session(user_id, folder, &format!("s-{unique}.bin"), declared, c.part_size)
        .await
        .map_err(e)?;
    if part_count(declared, c.part_size) != c.parts {
        return Err("part_count mismatch in generated case".into());
    }

    let mut latest: std::collections::BTreeMap<i64, Vec<u8>> = std::collections::BTreeMap::new();
    for (n, (raw, seed)) in c.sends.iter().enumerate() {
        let index = (*raw as i64) % c.parts;
        let bytes = content(*seed, n, expected_part_size(declared, c.part_size, index));
        UploadSessionService::put_part(session_id, user_id, index, Bytes::from(bytes.clone()))
            .await
            .map_err(|err| format!("send #{n} index {index}: {err:?}"))?;
        latest.insert(index, bytes);

        let for_index = row_count(session_id, Some(index)).await.map_err(e)?;
        if for_index != 1 {
            return Err(format!("send #{n}: {for_index} rows for index {index}, expected 1"));
        }
        let total = row_count(session_id, None).await.map_err(e)?;
        if total != latest.len() as i64 {
            return Err(format!("send #{n}: {total} rows, expected {}", latest.len()));
        }
        for (i, expected) in &latest {
            let stored = storage::get(&part_storage_path(session_id, *i)).await.map_err(e)?;
            if stored.as_ref() != expected.as_slice() {
                return Err(format!("send #{n}: stored part {i} is not the latest content"));
            }
        }
        let status = UploadSessionService::status(session_id, user_id)
            .await
            .map_err(|err| format!("status: {err:?}"))?;
        let expected_indexes: Vec<i64> = latest.keys().copied().collect();
        if status.received_parts != expected_indexes {
            return Err(format!(
                "send #{n}: received_parts {:?}, expected {expected_indexes:?}",
                status.received_parts
            ));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 33: Re-sending a part replaces rather than duplicates it
#[test]
fn resending_a_part_replaces_rather_than_duplicates_it() {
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
