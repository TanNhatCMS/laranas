//! Property test: chunked upload size is bounded by the remaining quota, not by
//! the single-request limit `UPLOAD_MAX_SIZE_MB` (Requirement 11.7).
//!
//! Runs the real `UploadSessionService::init` against an in-process SQLite
//! database (same setup as `upload_session_creation_prop.rs`). The single-request
//! limit is set to 1 MiB; each case picks a quota, some already-used bytes and a
//! declared size above the limit:
//! - size <= remaining quota: `init` succeeds (boundary size == remaining included);
//! - size > remaining quota: `init` fails with `QuotaExceeded` (HTTP 413) and no
//!   session row is written.

use app::services::quota::QuotaService;
use app::services::upload_sessions::{UploadError, UploadSessionService};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const LIMIT_MB: u64 = 1;
const LIMIT_BYTES: i64 = (LIMIT_MB as i64) * 1024 * 1024;

#[derive(Debug, Clone)]
struct Case {
    quota: i64,
    used: i64,
    size: i64,
}

fn case() -> impl Strategy<Value = Case> {
    (
        (LIMIT_BYTES + 1)..=4_000_000_000i64,
        0u8..=100,
        any::<prop::sample::Index>(),
        0u8..4,
    )
        .prop_map(|(quota, used_pct, index, kind)| {
            // Leave more than the single-request limit remaining so "within quota"
            // sizes above the limit exist; used is a percentage of the slack.
            let slack = quota - LIMIT_BYTES - 1;
            let used = slack * i64::from(used_pct) / 100;
            let remaining = quota - used; // > LIMIT_BYTES
            let size = match kind {
                // Exactly the remaining quota (accepted boundary).
                0 => remaining,
                // One byte over the remaining quota (rejected boundary).
                1 => remaining + 1,
                // Above the single-request limit, within remaining quota.
                2 => LIMIT_BYTES + 1 + index.index((remaining - LIMIT_BYTES) as usize) as i64,
                // Above remaining quota by an arbitrary amount.
                _ => remaining + 1 + index.index(1_000_000_000) as i64,
            };
            Case { quota, used, size }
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/upload-size-bound");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    let limit = LIMIT_MB.to_string();
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "upload-size-bound-test-secret-0123456789"),
            ("UPLOAD_MAX_SIZE_MB", limit.as_str()),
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

async fn session_count(user_id: u64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT COUNT(*) FROM upload_sessions WHERE user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

async fn check_case(c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    if c.size <= LIMIT_BYTES {
        return Err("generator produced a size within the single-request limit".into());
    }
    let user_id = insert_user().await.map_err(e)?;
    let folder_id = insert_folder(&format!("f-{}", uuid::Uuid::new_v4())).await.map_err(e)?;
    QuotaService::set_quota(user_id, c.quota).await.map_err(e)?;
    QuotaService::adjust(user_id, c.used).await.map_err(e)?;

    let remaining = c.quota - c.used;
    let result = UploadSessionService::init(user_id, folder_id, "big.bin", c.size, None).await;
    let sessions = session_count(user_id).await.map_err(e)?;

    if c.size <= remaining {
        let init = result.map_err(|err| format!("init rejected a size within remaining quota: {err:?}"))?;
        if init.session_id == 0 || sessions != 1 {
            return Err(format!(
                "accepted but session id {} / row count {sessions}",
                init.session_id
            ));
        }
    } else {
        match result {
            Err(UploadError::QuotaExceeded(_)) => {}
            other => return Err(format!("expected QuotaExceeded (413), got {other:?}")),
        }
        if sessions != 0 {
            return Err(format!("rejected init left {sessions} session row(s)"));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 38: Chunked upload size is bounded by quota, not by the single-request limit
#[test]
fn chunked_upload_size_is_bounded_by_quota_not_single_request_limit() {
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
