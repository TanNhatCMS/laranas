//! Property test: public file-request uploads are rejected by quota or expiry,
//! with quota taking precedence (Requirements 14.5, 14.7, 14.8).
//!
//! Runs the real handler `POST /api/v1/file-requests/upload` against an
//! in-process SQLite database migrated with the application's migrations and a
//! faked `local` storage disk. Postgres is not used.
//!
//! Each case picks whether the link is expired (past, future or no expiry) and
//! whether the 1-byte upload exceeds the creator's quota. Expected status:
//! - over quota (expired or not) => 413;
//! - within quota and expired => 410;
//! - within quota and valid => 200.

use app::models::User;
use app::services::permissions;
use app::services::quota::QuotaService;
use app::services::share_links::{generate_token, hash_token};
use laravel::db::{self, values};
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    over_quota: bool,
    /// `None` = no expiry; `Some(true)` = expired; `Some(false)` = future.
    expiry: Option<bool>,
    /// Seconds offset magnitude (>= 60) from now for expiry.
    offset: i64,
    /// Quota headroom in bytes when within quota.
    headroom: i64,
}

fn case() -> impl Strategy<Value = Case> {
    (
        any::<bool>(),
        prop_oneof![Just(None), Just(Some(true)), Just(Some(false))],
        60i64..1_000_000,
        1i64..1_000_000,
    )
        .prop_map(|(over_quota, expiry, offset, headroom)| Case {
            over_quota,
            expiry,
            offset,
            headroom,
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/file-request-limits");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "file-request-limits-test-secret-0123456789abcdef"),
        ])
        .create()
}

async fn insert_admin(quota: i64) -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Req', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id");
    permissions::assign_role(id, "admin").await?;
    QuotaService::set_quota(id, quota).await?;
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_root(name: &str) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, created_at, updated_at) \
         VALUES ({name}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("folder id");
    app::models::Folder::find_alive(id)
        .await?
        .expect("folder")
        .init_authored_folder()
        .await?;
    Ok(id)
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    // 1-byte upload: quota 0 is exceeded, quota >= 1 is not.
    let quota = if c.over_quota { 0 } else { c.headroom };
    let admin = insert_admin(quota).await.map_err(e)?;
    let root = insert_root(&format!("root-{}", uuid::Uuid::new_v4()))
        .await
        .map_err(e)?;

    let now: Timestamp = laravel::now().into();
    let expires_at: Option<Timestamp> = c.expiry.map(|expired| {
        let secs = now.as_second() + if expired { -c.offset } else { c.offset };
        Timestamp::from_second(secs).expect("timestamp")
    });
    let token = generate_token().map_err(e)?;
    let token_hash = hash_token(&token);
    db::table("file_requests")
        .insert(values! {
            folder_id: root,
            token_hash: token_hash,
            created_by: admin.id,
            expires_at: expires_at,
            created_at: now,
        })
        .await
        .map_err(e)?;

    let expected = if c.over_quota {
        413
    } else if c.expiry == Some(true) {
        410
    } else {
        200
    };

    let res = app
        .post("/api/v1/file-requests/upload")
        .header("accept", "application/json")
        .attach("files[]", Attachment::fake_image("dot.png", 1, 1))
        .form([("token", token.clone())])
        .await;
    let status = res.status().as_u16();
    if status != expected {
        return Err(format!("expected {expected}, got {status} ({})", res.json()));
    }

    let files = db::query!("SELECT COUNT(*) FROM files WHERE folder_id = {root} AND deleted_at IS NULL")
        .scalar::<i64>()
        .await
        .map_err(|x| format!("{x:?}"))?
        .unwrap_or(0);
    let want_files = i64::from(expected == 200);
    if files != want_files {
        return Err(format!("{files} files stored, expected {want_files}"));
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 55: File-request uploads are rejected by quota or expiry, with quota taking precedence
#[test]
fn file_request_uploads_rejected_by_quota_or_expiry_with_quota_precedence() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let _disk = storage::fake("local").expect("fake local disk");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, c).await {
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
