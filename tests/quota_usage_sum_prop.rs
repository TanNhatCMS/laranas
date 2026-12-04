//! Property test for `QuotaService` (Req 8.2, 8.5, 8.6).
//!
//! Runs the real `QuotaService` against an in-process SQLite database (enabled
//! for tests through the `database-sqlite` dev-dependency feature; Postgres is
//! not needed). The application is booted with `DB_CONNECTION=sqlite` and the
//! full migration set is applied by the test application's database refresh.
//!
//! Each case picks a user and applies a random sequence of operations that
//! follow the `QuotaService` convention (adjust quota first, then change the
//! data, inside one transaction): add a file, add a version, replace a file's
//! size, soft-delete a file (still counted, Req 8.6), and permanently delete a
//! file (`release_file` first). A plain Rust counter tracks the expected sum.
//! After every step `usage().used_bytes` must equal the counter; at the end
//! `compute_used` and `recalculate` must agree too.
//!
//! Inputs are generated up front with a proptest `TestRunner` (100 cases) and
//! checked in an async loop, so a failure prints the generated operations but
//! is not shrunk.

use app::models::File;
use app::services::quota::{QuotaService, parse_size};
use laravel::Application;
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;
const TS: &str = "2024-07-18 10:00:00";

#[derive(Debug, Clone)]
enum Op {
    AddFile(i64),
    AddVersion(usize, i64),
    Resize(usize, i64),
    SoftDelete(usize),
    Purge(usize),
}

fn op() -> impl Strategy<Value = Op> {
    let size = 0i64..5_000_000;
    prop_oneof![
        3 => size.clone().prop_map(Op::AddFile),
        3 => (any::<usize>(), size.clone()).prop_map(|(i, s)| Op::AddVersion(i, s)),
        2 => (any::<usize>(), size).prop_map(|(i, s)| Op::Resize(i, s)),
        1 => any::<usize>().prop_map(Op::SoftDelete),
        1 => any::<usize>().prop_map(Op::Purge),
    ]
}

fn sequences() -> Vec<Vec<Op>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = proptest::collection::vec(op(), 0..25);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn sqlite_app() -> Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/quota-usage-sum");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    );
    app::testing::configure()
        .with_envs([("DB_CONNECTION", "sqlite".to_owned()), ("DATABASE_URL", url)])
        .create()
}

/// One live (or soft-deleted) file of the user and the sizes it owns.
struct Tracked {
    id: u64,
    size: i64,
    versions: Vec<i64>,
    next_version: i32,
}

impl Tracked {
    fn total(&self) -> i64 {
        self.size + self.versions.iter().sum::<i64>()
    }
}

async fn run_case(case: usize, ops: &[Op], next_file_id: &mut u64) -> laravel::Result<()> {
    let user_id = case as u64 + 1;
    let username = format!("user{user_id}");
    db::query!(
        "INSERT INTO users (id, name, username, password, created_at, updated_at) \
         VALUES ({user_id}, {username}, {username}, 'x', {TS}, {TS})"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO folders (id, name, permission, created_at, updated_at) \
         VALUES ({user_id}, 'Home', 'read', {TS}, {TS})"
    )
    .insert()
    .await?;

    let mut files: Vec<Tracked> = Vec::new();
    let mut expected: i64 = 0;

    for (step, op) in ops.iter().enumerate() {
        match *op {
            Op::AddFile(size) => {
                let id = *next_file_id;
                *next_file_id += 1;
                let text = size.to_string();
                let name = format!("f{id}");
                db::transaction(async |_tx| {
                    QuotaService::adjust(user_id, size).await?;
                    db::query!(
                        "INSERT INTO files (id, name, path, \"type\", size, folder_id, user_id, created_at, updated_at) \
                         VALUES ({id}, {name}, 'p', 'file', {text}, {user_id}, {user_id}, {TS}, {TS})"
                    )
                    .insert()
                    .await?;
                    Ok(())
                })
                .await?;
                files.push(Tracked {
                    id,
                    size,
                    versions: vec![],
                    next_version: 1,
                });
                expected += size;
            }
            Op::AddVersion(i, size) if !files.is_empty() => {
                let n = files.len();
                let f = &mut files[i % n];
                let (file_id, number, text) = (f.id, f.next_version, size.to_string());
                db::transaction(async |_tx| {
                    QuotaService::adjust(user_id, size).await?;
                    db::query!(
                        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by, created_at) \
                         VALUES ({file_id}, {number}, {text}, 'h', 'v', {user_id}, {TS})"
                    )
                    .insert()
                    .await?;
                    Ok(())
                })
                .await?;
                f.next_version += 1;
                f.versions.push(size);
                expected += size;
            }
            Op::Resize(i, size) if !files.is_empty() => {
                let n = files.len();
                let f = &mut files[i % n];
                let (file_id, delta, text) = (f.id, size - f.size, size.to_string());
                db::transaction(async |_tx| {
                    QuotaService::adjust(user_id, delta).await?;
                    db::query!("UPDATE files SET size = {text} WHERE id = {file_id}")
                        .update()
                        .await?;
                    Ok(())
                })
                .await?;
                f.size = size;
                expected += delta;
            }
            Op::SoftDelete(i) if !files.is_empty() => {
                // Trashed files still count until permanently deleted (Req 8.6).
                let file_id = files[i % files.len()].id;
                db::query!("UPDATE files SET deleted_at = {TS} WHERE id = {file_id}")
                    .update()
                    .await?;
            }
            Op::Purge(i) if !files.is_empty() => {
                let f = files.remove(i % files.len());
                let file = File::find_with_trashed(f.id).await?.expect("tracked file exists");
                let file_id = f.id;
                db::transaction(async |_tx| {
                    QuotaService::release_file(&file).await?;
                    db::query!("DELETE FROM file_versions WHERE file_id = {file_id}")
                        .update()
                        .await?;
                    db::query!("DELETE FROM files WHERE id = {file_id}").update().await?;
                    Ok(())
                })
                .await?;
                expected -= f.total();
            }
            _ => {}
        }
        let used = QuotaService::usage(user_id).await?.used_bytes;
        assert_eq!(
            used, expected,
            "case {case} step {step} ({op:?}): used_bytes != sum of sizes"
        );
    }

    let sum: i64 = files.iter().map(Tracked::total).sum();
    assert_eq!(sum, expected, "case {case}: test bookkeeping");
    assert_eq!(
        QuotaService::compute_used(user_id).await?,
        expected,
        "case {case}: compute_used"
    );
    let recalculated = QuotaService::recalculate(Some(user_id)).await?;
    assert_eq!(recalculated, vec![(user_id, expected)], "case {case}: recalculate");
    assert_eq!(
        QuotaService::usage(user_id).await?.used_bytes,
        expected,
        "case {case}: after recalculate"
    );
    Ok(())
}

// Feature: laranas-drive-parity, Property 17: Used bytes always equal the sum of current file and version sizes
#[laravel::test(app = sqlite_app)]
async fn used_bytes_equal_sum_of_file_and_version_sizes() -> laravel::Result<()> {
    let mut next_file_id = 1;
    for (case, ops) in sequences().iter().enumerate() {
        if let Err(error) = run_case(case, ops, &mut next_file_id).await {
            panic!("case {case} errored: {error:?}\nops: {ops:#?}");
        }
    }
    Ok(())
}

#[test]
fn parse_size_matches_digit_strings() {
    // Sanity link to the size convention used when summing (strings of digits).
    assert_eq!(parse_size(1, "42"), 42);
}
