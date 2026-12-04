//! Property test: completing an upload assembles parts in order and verifies
//! size (Requirement 11.3).
//!
//! Runs the real `UploadSessionService::{put_part, complete}` against an
//! in-process SQLite database migrated with the application's migrations and a
//! faked `local` storage disk, like `file_version_retention_prop.rs`.
//! Postgres is not used.
//!
//! `UploadSessionService::init` always uses a 5 MiB part size, which would make
//! 100 cases slow. The session row is therefore inserted directly with a tiny
//! `part_size` (1..=8 bytes); `put_part` and `complete` derive everything from
//! the stored session, so the code under test is unchanged.
//!
//! For each case, parts of random content are uploaded in a random order (some
//! twice) and then `complete` is called:
//! - the created file's stored content equals the parts concatenated by
//!   ascending index, and its size equals the declared size;
//! - the session is `completed` and no temporary part object or row remains.
//!
//! A second check declares a different size than the stored parts add up to and
//! expects `SizeMismatch` with the session and parts kept.

use app::models::File;
use app::services::upload_sessions::{
    Completed, UploadError, UploadSessionService, expected_part_size, part_count, part_storage_path,
};
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    part_size: i64,
    /// Declared size: `(parts - 1) * part_size + last` with `1 <= last <= part_size`.
    declared: i64,
    /// Random bytes, truncated to `declared` and split into parts.
    data: Vec<u8>,
    /// Sort keys giving the (random) order parts are uploaded in.
    order_keys: Vec<u32>,
    /// Part indexes (mod count) that are uploaded a second time.
    resend: Vec<usize>,
}

fn case() -> impl Strategy<Value = Case> {
    (1i64..=8, 1usize..=6, 1i64..=8).prop_flat_map(|(part_size, parts, last_raw)| {
        let last = (last_raw - 1) % part_size + 1;
        let declared = (parts as i64 - 1) * part_size + last;
        (
            proptest::collection::vec(any::<u8>(), declared as usize),
            proptest::collection::vec(any::<u32>(), parts),
            proptest::collection::vec(0usize..16, 0..3),
        )
            .prop_map(move |(data, order_keys, resend)| Case {
                part_size,
                declared,
                data,
                order_keys,
                resend,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/upload-assembly");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "upload-assembly-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<u64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Upl', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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

async fn insert_session(
    user_id: u64,
    folder_id: u64,
    name: &str,
    declared: i64,
    part_size: i64,
) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO upload_sessions (user_id, folder_id, file_name, declared_size, part_size, status, \
         last_activity_at, created_at, updated_at) \
         VALUES ({user_id}, {folder_id}, {name}, {declared}, {part_size}, 'in_progress', \
         CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(
        db::query!("SELECT id FROM upload_sessions WHERE user_id = {user_id} AND file_name = {name}")
            .scalar::<u64>()
            .await?
            .expect("session id"),
    )
}

async fn session_status(session_id: u64) -> laravel::Result<String> {
    Ok(db::query!("SELECT status FROM upload_sessions WHERE id = {session_id}")
        .scalar::<String>()
        .await?
        .expect("status"))
}

async fn part_rows(session_id: u64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT COUNT(*) FROM upload_session_parts WHERE upload_session_id = {session_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

/// Slice of `data` that belongs to part `index`.
fn part_slice(c: &Case, index: i64) -> Vec<u8> {
    let start = (index * c.part_size) as usize;
    let len = expected_part_size(c.declared, c.part_size, index) as usize;
    c.data[start..start + len].to_vec()
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let unique = uuid::Uuid::new_v4();
    let folder = insert_folder(&format!("f-{unique}")).await.map_err(e)?;
    let name = format!("upload-{unique}.bin");
    let count = part_count(c.declared, c.part_size);
    if count as usize != c.order_keys.len() {
        return Err(format!("generator bug: {count} parts, {} keys", c.order_keys.len()));
    }

    // --- Size mismatch: a session declaring more than the stored parts hold. ---
    // The last part is replaced by a shorter object written straight to storage
    // (put_part would reject the wrong size), so the sum differs from `declared`.
    let bad_name = format!("bad-{unique}.bin");
    let bad_id = insert_session(user_id, folder, &bad_name, c.declared, c.part_size)
        .await
        .map_err(e)?;
    for index in 0..count {
        UploadSessionService::put_part(bad_id, user_id, index, Bytes::from(part_slice(c, index)))
            .await
            .map_err(|err| format!("bad put_part {index}: {err:?}"))?;
    }
    let last = count - 1;
    let last_len = expected_part_size(c.declared, c.part_size, last) as usize;
    let tampered_len = if last_len > 1 { last_len - 1 } else { last_len + 1 };
    storage::put(&part_storage_path(bad_id, last), Bytes::from(vec![0u8; tampered_len]))
        .await
        .map_err(e)?;
    match UploadSessionService::complete(bad_id, user_id, 5).await {
        Err(UploadError::SizeMismatch { declared, actual }) => {
            if declared != c.declared || actual == c.declared {
                return Err(format!("size mismatch reported declared={declared} actual={actual}"));
            }
        }
        other => return Err(format!("expected SizeMismatch, got {other:?}")),
    }
    if session_status(bad_id).await.map_err(e)? != "in_progress" {
        return Err("size mismatch changed the session status".into());
    }
    for index in 0..count {
        if !storage::exists(&part_storage_path(bad_id, index)).await.map_err(e)? {
            return Err(format!("size mismatch removed part {index}"));
        }
    }

    // --- Happy path: parts uploaded out of order are assembled in index order. ---
    let session_id = insert_session(user_id, folder, &name, c.declared, c.part_size)
        .await
        .map_err(e)?;
    let mut order: Vec<i64> = (0..count).collect();
    order.sort_by_key(|i| (c.order_keys[*i as usize], *i));
    for index in &order {
        UploadSessionService::put_part(session_id, user_id, *index, Bytes::from(part_slice(c, *index)))
            .await
            .map_err(|err| format!("put_part {index}: {err:?}"))?;
    }
    for r in &c.resend {
        let index = (*r as i64) % count;
        UploadSessionService::put_part(session_id, user_id, index, Bytes::from(part_slice(c, index)))
            .await
            .map_err(|err| format!("resend {index}: {err:?}"))?;
    }

    let completed = UploadSessionService::complete(session_id, user_id, 5)
        .await
        .map_err(|err| format!("complete: {err:?}"))?;
    let Completed::Created(file) = completed else {
        return Err("expected a newly created file".into());
    };
    let file = File::find_alive(file.id).await.map_err(e)?.ok_or("file row missing")?;
    if file.name.as_deref() != Some(name.as_str()) || file.folder_id != folder {
        return Err("created file has the wrong name or folder".into());
    }
    if file.size != c.declared.to_string() {
        return Err(format!("file size column {} != declared {}", file.size, c.declared));
    }
    let path = file.path.clone().ok_or("file has no path")?;
    let stored = storage::get(&path).await.map_err(e)?;
    if stored.len() as i64 != c.declared {
        return Err(format!("stored size {} != declared {}", stored.len(), c.declared));
    }
    if stored.as_ref() != c.data.as_slice() {
        return Err(format!(
            "assembled content differs: got {:?}, expected {:?}",
            stored.as_ref(),
            c.data
        ));
    }

    if session_status(session_id).await.map_err(e)? != "completed" {
        return Err("session is not completed".into());
    }
    for index in 0..count {
        if storage::exists(&part_storage_path(session_id, index))
            .await
            .map_err(e)?
        {
            return Err(format!("temporary part {index} remains"));
        }
    }
    if part_rows(session_id).await.map_err(e)? != 0 {
        return Err("upload_session_parts rows remain".into());
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 34: Completing an upload assembles parts in order and verifies size
#[test]
fn completing_an_upload_assembles_parts_in_order_and_verifies_size() {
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
