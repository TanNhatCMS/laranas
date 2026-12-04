//! Property test: querying an upload session reports exactly the parts received
//! (Requirement 11.5).
//!
//! Runs the real `UploadSessionService::put_part` / `status` against an
//! in-process SQLite database migrated with the application's migrations and a
//! faked `local` storage disk, the same approach as
//! `file_version_retention_prop.rs`. Postgres is not used.
//!
//! Each case inserts a session with a tiny `part_size` (so several parts are
//! cheap), plus a second session of the same user that also receives parts.
//! Parts are then sent in an arbitrary order, with repeats. After every send
//! `status` must return exactly the distinct indexes sent so far to that
//! session (ascending), never indexes sent to the other session, and a
//! session owned by another user must not be queryable.

use std::collections::BTreeSet;

use app::services::upload_sessions::{UploadError, UploadSessionService, expected_part_size, part_count};
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const PART_SIZE: i64 = 4;

#[derive(Debug, Clone)]
struct Case {
    declared_size: i64,
    other_declared_size: i64,
    /// Part indexes sent to the session under test (reduced modulo part count).
    sends: Vec<usize>,
    /// Part indexes sent to the other session (reduced modulo part count).
    other_sends: Vec<usize>,
}

fn case() -> impl Strategy<Value = Case> {
    (
        1i64..=20,
        1i64..=20,
        proptest::collection::vec(0usize..16, 0..10),
        proptest::collection::vec(0usize..16, 0..6),
    )
        .prop_map(|(declared_size, other_declared_size, sends, other_sends)| Case {
            declared_size,
            other_declared_size,
            sends,
            other_sends,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/upload-status");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "upload-status-test-secret-0123456789abcdef"),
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

async fn insert_session(user_id: i64, folder_id: i64, file_name: &str, declared_size: i64) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO upload_sessions (user_id, folder_id, file_name, declared_size, part_size, status, \
         last_activity_at, created_at, updated_at) \
         VALUES ({user_id}, {folder_id}, {file_name}, {declared_size}, {PART_SIZE}, 'in_progress', \
         CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(
        db::query!("SELECT id FROM upload_sessions WHERE file_name = {file_name}")
            .scalar::<i64>()
            .await?
            .expect("session id"),
    )
}

fn part_bytes(declared: i64, index: i64) -> Bytes {
    Bytes::from(vec![
        index as u8;
        expected_part_size(declared, PART_SIZE, index) as usize
    ])
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let up = |err: UploadError| format!("{err:?}");
    let user_id = insert_user().await.map_err(e)?;
    let stranger_id = insert_user().await.map_err(e)?;
    let unique = uuid::Uuid::new_v4();
    let folder = insert_folder(&format!("f-{unique}")).await.map_err(e)?;
    let session = insert_session(user_id, folder, &format!("a-{unique}.bin"), c.declared_size)
        .await
        .map_err(e)?;
    let other = insert_session(user_id, folder, &format!("b-{unique}.bin"), c.other_declared_size)
        .await
        .map_err(e)?;

    let count = part_count(c.declared_size, PART_SIZE);
    let other_count = part_count(c.other_declared_size, PART_SIZE);

    let initial = UploadSessionService::status(session, user_id).await.map_err(up)?;
    if !initial.received_parts.is_empty() {
        return Err(format!("fresh session reports parts {:?}", initial.received_parts));
    }

    let mut expected: BTreeSet<i64> = BTreeSet::new();
    let mut other_iter = c.other_sends.iter();
    for (step, raw) in c.sends.iter().enumerate() {
        let index = (*raw as i64) % count;
        UploadSessionService::put_part(session, user_id, index, part_bytes(c.declared_size, index))
            .await
            .map_err(up)?;
        expected.insert(index);

        if step % 2 == 0 {
            if let Some(raw_other) = other_iter.next() {
                let other_index = (*raw_other as i64) % other_count;
                UploadSessionService::put_part(
                    other,
                    user_id,
                    other_index,
                    part_bytes(c.other_declared_size, other_index),
                )
                .await
                .map_err(up)?;
            }
        }

        let status = UploadSessionService::status(session, user_id).await.map_err(up)?;
        let want: Vec<i64> = expected.iter().copied().collect();
        if status.received_parts != want {
            return Err(format!(
                "after send #{step} (index {index}): reported {:?}, expected {want:?}",
                status.received_parts
            ));
        }
        if status.part_count != count {
            return Err(format!("part_count {} expected {count}", status.part_count));
        }
    }

    // Other sessions of the same user never leak into this session's report.
    for raw_other in other_iter {
        let other_index = (*raw_other as i64) % other_count;
        UploadSessionService::put_part(
            other,
            user_id,
            other_index,
            part_bytes(c.other_declared_size, other_index),
        )
        .await
        .map_err(up)?;
    }
    let status = UploadSessionService::status(session, user_id).await.map_err(up)?;
    let want: Vec<i64> = expected.iter().copied().collect();
    if status.received_parts != want {
        return Err(format!(
            "final: reported {:?}, expected {want:?}",
            status.received_parts
        ));
    }

    // A different user cannot query the session.
    match UploadSessionService::status(session, stranger_id).await {
        Err(UploadError::NotFound) => {}
        other => return Err(format!("stranger status should be NotFound, got {other:?}")),
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 36: Querying a session reports exactly the parts received
#[test]
fn querying_a_session_reports_exactly_the_parts_received() {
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
