//! Property test: upload session creation returns a usable session (Requirement 11.1).
//!
//! Runs the real `UploadSessionService::init` against an in-process SQLite
//! database migrated with the application's migrations and a faked `local`
//! storage disk, the same approach as `file_version_retention_prop.rs`.
//! Postgres is not used.
//!
//! Each case creates a user with a random quota, a folder, and a valid init
//! request (non-empty, possibly space-padded name; size in `1..=quota`, so the
//! quota boundary is included). Then:
//! - `init` succeeds with a positive session id, `part_size == DEFAULT_PART_SIZE`
//!   and `part_count == ceil(size / part_size)`;
//! - the stored row is `in_progress`, belongs to the user and folder, and holds
//!   the trimmed name and declared size;
//! - `status` returns the session with no received parts;
//! - for small sizes, part 0 can be uploaded and then shows up in `status`.

use app::services::quota::QuotaService;
use app::services::upload_sessions::{
    DEFAULT_PART_SIZE, STATUS_IN_PROGRESS, UploadSessionService, expected_part_size, part_count,
};
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    name: String,
    left_pad: usize,
    right_pad: usize,
    quota: i64,
    /// Fraction selector inside `1..=quota`; `boundary` forces size == quota.
    size: i64,
}

fn case() -> impl Strategy<Value = Case> {
    (
        "[a-zA-Z0-9_-]{1,12}(\\.[a-z]{2,4})?",
        0usize..3,
        0usize..3,
        1i64..=2_000_000_000,
        any::<prop::sample::Index>(),
        0u8..4,
    )
        .prop_flat_map(|(name, left_pad, right_pad, quota, index, kind)| {
            // kind 0: tiny (uploadable part), 1: boundary == quota, otherwise anywhere.
            let tiny = quota.min(4096);
            let size = match kind {
                0 => 1 + index.index(tiny as usize) as i64,
                1 => quota,
                _ => 1 + index.index(quota as usize) as i64,
            };
            Just(Case {
                name,
                left_pad,
                right_pad,
                quota,
                size,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/upload-session-creation");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "upload-session-creation-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_user() -> laravel::Result<u64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Up', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let folder_id = insert_folder(&format!("f-{}", uuid::Uuid::new_v4())).await.map_err(e)?;
    QuotaService::set_quota(user_id, c.quota).await.map_err(e)?;

    let padded = format!("{}{}{}", " ".repeat(c.left_pad), c.name, " ".repeat(c.right_pad));
    let init = UploadSessionService::init(user_id, folder_id, &padded, c.size, None)
        .await
        .map_err(|err| format!("init failed: {err:?}"))?;

    if init.session_id == 0 {
        return Err(format!("session id {} is not positive", init.session_id));
    }
    if init.part_size != DEFAULT_PART_SIZE || init.part_size <= 0 {
        return Err(format!("unexpected part size {}", init.part_size));
    }
    let expected_parts = (c.size + init.part_size - 1) / init.part_size;
    if init.part_count != expected_parts || init.part_count != part_count(c.size, init.part_size) {
        return Err(format!("part_count {} expected {expected_parts}", init.part_count));
    }

    // Stored row.
    let row = db::query!(
        "SELECT user_id, folder_id, file_name, declared_size, part_size, status \
         FROM upload_sessions WHERE id = {init.session_id}"
    )
    .select_one()
    .await
    .map_err(e)?
    .ok_or("session row missing")?;
    let status: String = row.try_get("status").map_err(e)?;
    if status != STATUS_IN_PROGRESS {
        return Err(format!("status {status}, expected in_progress"));
    }
    let checks = [
        ("user_id", row.try_get::<i64>("user_id").map_err(e)?, user_id as i64),
        (
            "folder_id",
            row.try_get::<i64>("folder_id").map_err(e)?,
            folder_id as i64,
        ),
        ("declared_size", row.try_get::<i64>("declared_size").map_err(e)?, c.size),
        ("part_size", row.try_get::<i64>("part_size").map_err(e)?, init.part_size),
    ];
    for (field, got, want) in checks {
        if got != want {
            return Err(format!("row {field} = {got}, expected {want}"));
        }
    }
    let stored_name: String = row.try_get("file_name").map_err(e)?;
    if stored_name != c.name {
        return Err(format!("stored name {stored_name:?}, expected {:?}", c.name));
    }

    // Usable: queryable with nothing received.
    let st = UploadSessionService::status(init.session_id, user_id)
        .await
        .map_err(|err| format!("status failed: {err:?}"))?;
    if st.session.id != init.session_id || st.session.status != STATUS_IN_PROGRESS {
        return Err("status returned a different or non in_progress session".into());
    }
    if !st.received_parts.is_empty() || st.part_count != init.part_count {
        return Err(format!(
            "fresh session: received {:?}, part_count {}",
            st.received_parts, st.part_count
        ));
    }

    // Usable: the first part is accepted when it is small enough to send cheaply.
    let first = expected_part_size(c.size, init.part_size, 0);
    if first <= 4096 {
        UploadSessionService::put_part(init.session_id, user_id, 0, Bytes::from(vec![7u8; first as usize]))
            .await
            .map_err(|err| format!("put_part failed: {err:?}"))?;
        let st = UploadSessionService::status(init.session_id, user_id)
            .await
            .map_err(|err| format!("{err:?}"))?;
        if st.received_parts != vec![0] {
            return Err(format!("after put_part received {:?}", st.received_parts));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 32: Upload session creation returns a usable session
#[test]
fn upload_session_creation_returns_a_usable_session() {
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
