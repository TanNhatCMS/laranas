//! Property test: shared drive content is attributed to the drive for quota
//! (Requirement 14.3).
//!
//! Runs the real `QuotaService` (`account_for`, `adjust_in`, `check_upload_in`,
//! `drive_usage`, `usage`) against an in-process SQLite database migrated with
//! the application's migrations, like `quota_atomic_prop.rs`. Postgres is not used.
//!
//! Each case creates two users, a shared drive (root folder + child folder) and
//! a personal folder, then runs random uploads by either user into either a drive
//! folder or the personal folder. Following the convention in `quota.rs`, each
//! upload calls `adjust_in` before inserting the file. After every upload:
//! - `account_for` is `Drive(id)` for drive folders and `User(uploader)` otherwise;
//! - `drive_usage.used_bytes` equals the model total of bytes uploaded into the
//!   drive tree (by anyone) and the drive file count matches;
//! - each user's `usage.used_bytes` equals only that user's personal uploads;
//! - `check_upload_in` into a drive folder decides against the drive quota and
//!   into the personal folder against the uploader's quota.

use app::services::quota::{QuotaAccount, QuotaService, would_exceed};
use laravel::config::Env;
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Upload {
    /// 0 or 1: which member uploads.
    user: usize,
    /// 0 = drive root, 1 = drive child, 2 = personal folder of the uploader.
    place: usize,
    size: i64,
}

fn upload() -> impl Strategy<Value = Upload> {
    (0usize..2, 0usize..3, prop_oneof![Just(0i64), 1i64..2_000_000]).prop_map(|(user, place, size)| Upload {
        user,
        place,
        size,
    })
}

fn sequences() -> Vec<Vec<Upload>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = proptest::collection::vec(upload(), 1..12);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/shared-drive-quota");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "shared-drive-quota-test-secret-0123456789abcdef"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
        ]))
        .refresh_database()
        .create()
}

async fn insert_folder(name: &str, parent: Option<u64>) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, {parent}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("folder id"))
}

async fn insert_user() -> laravel::Result<u64> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Quota', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<u64>()
        .await?
        .expect("user id"))
}

async fn insert_drive(root: u64, created_by: u64) -> laravel::Result<u64> {
    let name = format!("drive-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO shared_drives (name, root_folder_id, created_by, created_at, updated_at) \
         VALUES ({name}, {root}, {created_by}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(db::query!("SELECT id FROM shared_drives WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("drive id"))
}

async fn check_sequence(ops: &[Upload]) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let users = [insert_user().await.map_err(e)?, insert_user().await.map_err(e)?];
    let drive_root = insert_folder(&format!("droot-{}", uuid::Uuid::new_v4()), None)
        .await
        .map_err(e)?;
    let drive_child = insert_folder(&format!("dchild-{}", uuid::Uuid::new_v4()), Some(drive_root))
        .await
        .map_err(e)?;
    let personal = [
        insert_folder(&format!("p0-{}", uuid::Uuid::new_v4()), None)
            .await
            .map_err(e)?,
        insert_folder(&format!("p1-{}", uuid::Uuid::new_v4()), None)
            .await
            .map_err(e)?,
    ];
    let drive_id = insert_drive(drive_root, users[0]).await.map_err(e)?;

    let mut drive_total: i64 = 0;
    let mut drive_files: i64 = 0;
    let mut user_total = [0i64; 2];

    for (n, op) in ops.iter().enumerate() {
        let uploader = users[op.user];
        let folder_id = match op.place {
            0 => drive_root,
            1 => drive_child,
            _ => personal[op.user],
        };
        let in_drive = op.place < 2;

        let account = QuotaService::account_for(uploader, folder_id).await.map_err(e)?;
        let expected = if in_drive {
            QuotaAccount::Drive(drive_id)
        } else {
            QuotaAccount::User(uploader)
        };
        if account != expected {
            return Err(format!("op {n} {op:?}: account {account:?} != {expected:?}"));
        }

        // check_upload_in decides against the attributed account.
        let (used, quota) = if in_drive {
            let u = QuotaService::drive_usage(drive_id).await.map_err(e)?;
            (u.used_bytes, u.quota_bytes)
        } else {
            let u = QuotaService::usage(uploader).await.map_err(e)?;
            (u.used_bytes, u.quota_bytes)
        };
        let check = QuotaService::check_upload_in(uploader, folder_id, op.size)
            .await
            .map_err(e)?;
        if check.is_some() != would_exceed(used, quota, op.size) {
            return Err(format!(
                "op {n} {op:?}: check_upload_in {check:?} used {used} quota {quota}"
            ));
        }

        // Upload: quota first, then data, as in the documented convention.
        let size_text = op.size.to_string();
        let name = format!("f-{}", uuid::Uuid::new_v4());
        let size = op.size;
        db::transaction(async |_tx| {
            QuotaService::adjust_in(uploader, folder_id, size).await?;
            db::query!(
                "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
                 VALUES ({name}, 'p', 'file', {size_text}, {folder_id}, {uploader}, \
                 CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
            )
            .insert()
            .await?;
            Ok(())
        })
        .await
        .map_err(e)?;

        if in_drive {
            drive_total += op.size;
            drive_files += 1;
        } else {
            user_total[op.user] += op.size;
        }

        let drive = QuotaService::drive_usage(drive_id).await.map_err(e)?;
        if drive.used_bytes != drive_total || drive.file_count != drive_files {
            return Err(format!(
                "op {n} {op:?}: drive used {} files {} != model {drive_total} / {drive_files}",
                drive.used_bytes, drive.file_count
            ));
        }
        let computed = QuotaService::compute_drive_used(drive_id).await.map_err(e)?;
        if computed != drive_total {
            return Err(format!("op {n} {op:?}: compute_drive_used {computed} != {drive_total}"));
        }
        for (i, user) in users.iter().enumerate() {
            let usage = QuotaService::usage(*user).await.map_err(e)?;
            if usage.used_bytes != user_total[i] {
                return Err(format!(
                    "op {n} {op:?}: user {i} used {} != personal model {}",
                    usage.used_bytes, user_total[i]
                ));
            }
            let computed = QuotaService::compute_used(*user).await.map_err(e)?;
            if computed != user_total[i] {
                return Err(format!(
                    "op {n} {op:?}: compute_used user {i} {computed} != {}",
                    user_total[i]
                ));
            }
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 53: Shared drive content is attributed to the drive for quota
#[test]
fn shared_drive_content_is_attributed_to_the_drive_for_quota() {
    let cases = sequences();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, ops) in cases.iter().enumerate() {
                if let Err(message) = check_sequence(ops).await {
                    panic!("case {n} failed: {message}\nops: {ops:#?}");
                }
            }
        }));
}
