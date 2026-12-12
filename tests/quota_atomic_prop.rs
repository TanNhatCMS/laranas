//! Property test: quota usage changes atomically with the triggering change
//! (Requirement 8.4).
//!
//! Runs the real `QuotaService` (`adjust`, `release_file`,
//! `release_folder_tree`) against an in-process SQLite database migrated with
//! the application's migrations (`refresh_database`), the same approach as
//! `migration_preservation_prop.rs`. Postgres is not used.
//!
//! Each case creates a fresh user and a folder tree (root + child), then runs a
//! random sequence of operations. Every operation changes `user_quotas.used_bytes`
//! and the `files` / `file_versions` rows inside ONE `db::transaction`, following
//! the convention documented in `src/services/quota.rs` (quota call first, data
//! change second). A random subset of operations fails after both writes, so the
//! transaction rolls back. After every operation:
//! - committed: `used_bytes` moved by exactly the change and equals both an
//!   independently tracked model total and `QuotaService::compute_used`;
//! - rolled back: `user_quotas` row (or its absence), `files` and `file_versions`
//!   are identical to the snapshot taken before the operation.
//!
//! Inputs are generated up front with a proptest `TestRunner` and checked in
//! an async loop (shrinking is not applied; a failure prints the operations).

use app::models::File;
use app::services::quota::QuotaService;
use laravel::config::Env;
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
enum Op {
    /// Upload a new file of `size` bytes into the root (`child == false`) or child folder.
    Upload { size: i64, child: bool, fail: bool },
    /// Add a version of `size` bytes to the `pick`-th existing file.
    AddVersion { size: i64, pick: usize, fail: bool },
    /// Permanently delete the `pick`-th existing file (`release_file`).
    DeleteFile { pick: usize, fail: bool },
    /// Permanently delete every file in the root folder tree (`release_folder_tree`).
    PurgeTree { fail: bool },
}

fn op() -> impl Strategy<Value = Op> {
    let size = prop_oneof![Just(0i64), 1i64..2_000_000];
    prop_oneof![
        4 => (size.clone(), any::<bool>(), proptest::bool::weighted(0.3))
            .prop_map(|(size, child, fail)| Op::Upload { size, child, fail }),
        2 => (size, any::<usize>(), proptest::bool::weighted(0.3))
            .prop_map(|(size, pick, fail)| Op::AddVersion { size, pick, fail }),
        2 => (any::<usize>(), proptest::bool::weighted(0.3))
            .prop_map(|(pick, fail)| Op::DeleteFile { pick, fail }),
        1 => proptest::bool::weighted(0.3).prop_map(|fail| Op::PurgeTree { fail }),
    ]
}

fn sequences() -> Vec<Vec<Op>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = proptest::collection::vec(op(), 1..14);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

/// Application on a private SQLite file; every test runs in a rolled-back transaction.
fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/quota-atomic");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "quota-atomic-test-secret-0123456789abcdef"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
        ]))
        .refresh_database()
        .create()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    /// `None` when the user has no `user_quotas` row.
    quota: Option<i64>,
    files: Vec<(u64, String)>,
    versions: Vec<(u64, String)>,
}

async fn snapshot(user_id: u64) -> laravel::Result<Snapshot> {
    let quota = db::query!("SELECT used_bytes FROM user_quotas WHERE user_id = {user_id}")
        .select_one()
        .await?
        .map(|row| row.try_get::<i64>("used_bytes"))
        .transpose()?;
    let mut files = Vec::new();
    for row in db::query!("SELECT id, size FROM files WHERE user_id = {user_id} ORDER BY id")
        .select()
        .await?
    {
        files.push((row.try_get::<u64>("id")?, row.try_get::<String>("size")?));
    }
    let mut versions = Vec::new();
    for row in db::query!(
        "SELECT v.id AS id, v.size AS size FROM file_versions v \
         JOIN files f ON f.id = v.file_id WHERE f.user_id = {user_id} ORDER BY v.id"
    )
    .select()
    .await?
    {
        versions.push((row.try_get::<u64>("id")?, row.try_get::<String>("size")?));
    }
    Ok(Snapshot { quota, files, versions })
}

fn sum(items: &[(u64, String)]) -> i64 {
    items.iter().map(|(_, size)| size.parse::<i64>().unwrap()).sum()
}

async fn insert_folder(name: &str, parent: Option<u64>) -> laravel::Result<u64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, {parent}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await?
        .expect("folder id");
    Ok(id)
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

/// Delete a file row and its versions (the data change paired with a release).
async fn delete_file_rows(file_id: u64) -> laravel::Result<()> {
    db::query!("DELETE FROM file_versions WHERE file_id = {file_id}")
        .update()
        .await?;
    db::query!("DELETE FROM files WHERE id = {file_id}").update().await?;
    Ok(())
}

/// Runs one operation inside a single transaction. Returns the expected change of
/// `used_bytes` when it commits. `fail` makes the transaction return an error after
/// both the quota write and the data write have been made.
async fn run_op(user_id: u64, folders: (u64, u64), op: &Op, before: &Snapshot) -> (laravel::Result<()>, i64) {
    let (root, child) = folders;
    match op {
        Op::Upload {
            size,
            child: in_child,
            fail,
        } => {
            let (size, fail) = (*size, *fail);
            let folder_id = if *in_child { child } else { root };
            let name = format!("f-{}", uuid::Uuid::new_v4());
            let size_text = size.to_string();
            let result = db::transaction(async |_tx| {
                QuotaService::adjust(user_id, size).await?;
                db::query!(
                    "INSERT INTO files (name, path, type, size, folder_id, user_id, created_at, updated_at) \
                     VALUES ({name}, 'p', 'file', {size_text}, {folder_id}, {user_id}, \
                     CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
                )
                .insert()
                .await?;
                if fail {
                    return Err(laravel::Error::msg("simulated failure after quota and data writes"));
                }
                Ok(())
            })
            .await;
            (result, size)
        }
        Op::AddVersion { size, pick, fail } => {
            let (size, fail) = (*size, *fail);
            if before.files.is_empty() {
                return (Ok(()), 0);
            }
            let file_id = before.files[pick % before.files.len()].0;
            let size_text = size.to_string();
            let number = before.versions.len() as i64 + 1_000 + uuid::Uuid::new_v4().as_u128() as i64 % 1_000_000;
            let hash = uuid::Uuid::new_v4().to_string();
            let result = db::transaction(async |_tx| {
                QuotaService::adjust(user_id, size).await?;
                db::query!(
                    "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
                     VALUES ({file_id}, {number}, {size_text}, {hash}, 'v', {user_id})"
                )
                .insert()
                .await?;
                if fail {
                    return Err(laravel::Error::msg("simulated failure after quota and data writes"));
                }
                Ok(())
            })
            .await;
            (result, size)
        }
        Op::DeleteFile { pick, fail } => {
            let fail = *fail;
            if before.files.is_empty() {
                return (Ok(()), 0);
            }
            let file_id = before.files[pick % before.files.len()].0;
            let file_size: i64 = before
                .files
                .iter()
                .find(|(id, _)| *id == file_id)
                .unwrap()
                .1
                .parse()
                .unwrap();
            let version_sizes = db::query!("SELECT size FROM file_versions WHERE file_id = {file_id}")
                .select()
                .await
                .expect("versions")
                .iter()
                .map(|row| row.try_get::<String>("size").unwrap().parse::<i64>().unwrap())
                .sum::<i64>();
            let file = File::find(file_id).await.expect("find").expect("file exists");
            let result = db::transaction(async |_tx| {
                QuotaService::release_file(&file).await?;
                delete_file_rows(file_id).await?;
                if fail {
                    return Err(laravel::Error::msg("simulated failure after quota and data writes"));
                }
                Ok(())
            })
            .await;
            (result, -(file_size + version_sizes))
        }
        Op::PurgeTree { fail } => {
            let fail = *fail;
            // The tree holds every file the user owns (all are in root or child).
            let total = sum(&before.files) + sum(&before.versions);
            let ids: Vec<u64> = before.files.iter().map(|(id, _)| *id).collect();
            let result = db::transaction(async |_tx| {
                QuotaService::release_folder_tree(root).await?;
                for id in &ids {
                    delete_file_rows(*id).await?;
                }
                if fail {
                    return Err(laravel::Error::msg("simulated failure after quota and data writes"));
                }
                Ok(())
            })
            .await;
            (result, -total)
        }
    }
}

async fn check_sequence(ops: &[Op]) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user_id = insert_user().await.map_err(e)?;
    let root = insert_folder(&format!("root-{}", uuid::Uuid::new_v4()), None)
        .await
        .map_err(e)?;
    let child = insert_folder(&format!("child-{}", uuid::Uuid::new_v4()), Some(root))
        .await
        .map_err(e)?;

    // Independent model of the committed total (the user starts empty).
    let mut model: i64 = 0;
    for (n, op) in ops.iter().enumerate() {
        let before = snapshot(user_id).await.map_err(e)?;
        let (result, delta) = run_op(user_id, (root, child), op, &before).await;
        let after = snapshot(user_id).await.map_err(e)?;
        let failed = result.is_err();

        let should_fail = matches!(
            op,
            Op::Upload { fail: true, .. }
                | Op::AddVersion { fail: true, .. }
                | Op::DeleteFile { fail: true, .. }
                | Op::PurgeTree { fail: true }
        );
        let noop = delta == 0 && matches!(op, Op::AddVersion { .. } | Op::DeleteFile { .. }) && before.files.is_empty();
        if failed != (should_fail && !noop) {
            return Err(format!("op {n} {op:?}: unexpected result {result:?}"));
        }

        if failed {
            // Rollback: quota row (or its absence), files and versions are untouched.
            if before != after {
                return Err(format!(
                    "op {n} {op:?}: rollback changed state\n before: {before:?}\n after:  {after:?}"
                ));
            }
            continue;
        }

        model += delta;
        // A committed no-op (nothing to release) legitimately leaves no row.
        let used = match after.quota {
            Some(used) => used,
            None if model == 0 => 0,
            None => return Err(format!("op {n} {op:?}: committed but no quota row")),
        };
        if used != model {
            return Err(format!("op {n} {op:?}: used_bytes {used} != model {model}"));
        }
        let data = sum(&after.files) + sum(&after.versions);
        if data != model {
            return Err(format!("op {n} {op:?}: stored sizes {data} != model {model}"));
        }
        let computed = QuotaService::compute_used(user_id).await.map_err(e)?;
        if computed != used {
            return Err(format!("op {n} {op:?}: compute_used {computed} != used_bytes {used}"));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 19: Quota usage updates atomically with the triggering change
#[test]
fn quota_usage_updates_atomically_with_the_triggering_change() {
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

/// Example: the very first operation fails, so even the lazily created
/// `user_quotas` row must not survive; a later committed upload then counts the
/// file exactly once.
#[test]
fn rolled_back_first_upload_leaves_no_quota_row_and_is_not_double_counted() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let ops = [
                Op::Upload {
                    size: 500,
                    child: false,
                    fail: true,
                },
                Op::Upload {
                    size: 700,
                    child: true,
                    fail: false,
                },
            ];
            check_sequence(&ops).await.expect("sequence holds");
        }));
}
