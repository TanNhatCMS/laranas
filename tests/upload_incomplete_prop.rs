//! Property test: incomplete or mismatched completion is rejected without
//! losing the session (Requirement 11.4).
//!
//! Runs the real `UploadSessionService::complete` against an in-process SQLite
//! database migrated with the application's migrations and a faked `local`
//! storage disk, the same approach as `file_version_retention_prop.rs`.
//! Postgres is not used. Sessions are inserted with a tiny `part_size` so
//! cases stay small.
//!
//! Each case builds a session of 2..=4 parts and then either
//! - leaves a non-empty subset of parts unsent (or sent but with the stored
//!   object lost), expecting `MissingParts` with exactly those indexes; or
//! - sends every part but replaces one stored part with a different length,
//!   expecting `SizeMismatch` with the declared and actual totals.
//!
//! After the rejected `complete`, the session is still `in_progress`, the same
//! parts are reported received, every stored part object that existed still
//! exists, and no file was created in the folder.

use app::services::upload_sessions::{UploadError, UploadSessionService, part_count, part_storage_path};
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
enum Defect {
    /// Parts at these indexes (non-empty) are never sent.
    Unsent(Vec<usize>),
    /// Parts at these indexes (non-empty) are sent, then their objects vanish.
    Lost(Vec<usize>),
    /// All parts sent; part `index` is overwritten with `len` bytes (!= expected).
    WrongSize { index: usize, len: usize },
}

#[derive(Debug, Clone)]
struct Case {
    part_size: i64,
    parts: usize,
    last_len: i64,
    defect: Defect,
}

fn case() -> impl Strategy<Value = Case> {
    (1i64..=8, 2usize..=4).prop_flat_map(|(part_size, parts)| {
        let last_len = 1i64..=part_size;
        let mask =
            proptest::collection::vec(any::<bool>(), parts).prop_filter("non-empty subset", |m| m.iter().any(|b| *b));
        let defect = prop_oneof![
            mask.clone().prop_map(|m| Defect::Unsent(indexes(&m))),
            mask.prop_map(|m| Defect::Lost(indexes(&m))),
            (0..parts, 0usize..=12).prop_map(|(index, len)| Defect::WrongSize { index, len }),
        ];
        (last_len, defect).prop_map(move |(last_len, defect)| Case {
            part_size,
            parts,
            last_len,
            defect,
        })
    })
}

fn indexes(mask: &[bool]) -> Vec<usize> {
    mask.iter().enumerate().filter(|(_, b)| **b).map(|(i, _)| i).collect()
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/upload-incomplete");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "upload-incomplete-test-secret-0123456789"),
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
    Ok(db::query!("SELECT id FROM upload_sessions WHERE file_name = {name}")
        .scalar::<u64>()
        .await?
        .expect("session id"))
}

async fn file_count(folder_id: u64) -> laravel::Result<i64> {
    Ok(db::query!("SELECT COUNT(*) FROM files WHERE folder_id = {folder_id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0))
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let unique = uuid::Uuid::new_v4();
    let folder = insert_folder(&format!("f-{unique}")).await.map_err(e)?;
    let declared = (c.parts as i64 - 1) * c.part_size + c.last_len;
    let name = format!("big-{unique}.bin");
    let session_id = insert_session(user_id, folder, &name, declared, c.part_size)
        .await
        .map_err(e)?;
    if part_count(declared, c.part_size) != c.parts as i64 {
        return Err("generator produced inconsistent part count".into());
    }
    let expected_len = |i: usize| if i + 1 == c.parts { c.last_len } else { c.part_size } as usize;

    let unsent: &[usize] = if let Defect::Unsent(v) = &c.defect { v } else { &[] };
    for i in (0..c.parts).filter(|i| !unsent.contains(i)) {
        let content = Bytes::from(vec![i as u8 + 1; expected_len(i)]);
        UploadSessionService::put_part(session_id, user_id, i as i64, content)
            .await
            .map_err(|err| format!("put_part {i}: {err:?}"))?;
    }
    let mut expected_missing: Vec<i64> = unsent.iter().map(|i| *i as i64).collect();
    let mut expected_actual = declared;
    match &c.defect {
        Defect::Unsent(_) => {}
        Defect::Lost(lost) => {
            for i in lost {
                storage::delete(&part_storage_path(session_id, *i as i64))
                    .await
                    .map_err(e)?;
                expected_missing.push(*i as i64);
            }
        }
        Defect::WrongSize { index, len } => {
            let right = expected_len(*index);
            // Length must actually differ from the expected one.
            let len = if *len == right { right + 1 } else { *len };
            storage::put(
                &part_storage_path(session_id, *index as i64),
                Bytes::from(vec![0xEE; len]),
            )
            .await
            .map_err(e)?;
            expected_actual = declared - right as i64 + len as i64;
        }
    }
    expected_missing.sort_unstable();

    let before = UploadSessionService::status(session_id, user_id)
        .await
        .map_err(|err| format!("status before: {err:?}"))?;
    let mut existing_before = Vec::new();
    for i in 0..c.parts as i64 {
        if storage::exists(&part_storage_path(session_id, i)).await.map_err(e)? {
            existing_before.push(i);
        }
    }

    let result = UploadSessionService::complete(session_id, user_id, 5).await;
    match (&c.defect, result) {
        (Defect::WrongSize { .. }, Err(UploadError::SizeMismatch { declared: d, actual })) => {
            if d != declared || actual != expected_actual {
                return Err(format!(
                    "size mismatch detail wrong: declared {d} actual {actual}, expected {declared}/{expected_actual}"
                ));
            }
        }
        (Defect::Unsent(_) | Defect::Lost(_), Err(UploadError::MissingParts(missing))) => {
            if missing != expected_missing {
                return Err(format!("missing {missing:?}, expected {expected_missing:?}"));
            }
        }
        (_, other) => return Err(format!("unexpected complete result: {other:?}")),
    }

    // The session survives in its prior state.
    let after = UploadSessionService::status(session_id, user_id)
        .await
        .map_err(|err| format!("status after: {err:?}"))?;
    if after.session.status != "in_progress" || after.session.status != before.session.status {
        return Err(format!("session status changed to {}", after.session.status));
    }
    if after.received_parts != before.received_parts || after.part_count != before.part_count {
        return Err(format!(
            "received parts changed: {:?} -> {:?}",
            before.received_parts, after.received_parts
        ));
    }
    if after.session.declared_size != declared {
        return Err("declared size changed".into());
    }
    for i in &existing_before {
        if !storage::exists(&part_storage_path(session_id, *i)).await.map_err(e)? {
            return Err(format!("stored part {i} was deleted"));
        }
    }
    if file_count(folder).await.map_err(e)? != 0 {
        return Err("a file was created despite rejection".into());
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 35: Incomplete or mismatched completion is rejected without losing the session
#[test]
fn incomplete_or_mismatched_completion_is_rejected_without_losing_the_session() {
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
