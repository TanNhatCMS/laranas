//! Property 12: `DiskRegistry::set_default` always leaves exactly one disk with
//! `is_default = true` (Requirement 4.2).
//!
//! Each case registers 2..6 local disks on a shared temporary SQLite database
//! and runs a random sequence of `set_default` calls, some with ids that do not
//! exist. After every call exactly one row is the default: the disk chosen by
//! the call, or the previous default when the call returned `NotFound`.
//! A final case runs several `set_default` calls concurrently.
//!
//! Inputs are generated up front with a proptest `TestRunner` (no shrinking).

use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskError, DiskRegistry, LocalDiskConfig};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 25;
const MISSING_BASE: u64 = 9_000_000;

/// Number of disks and the sequence of picks; a pick `>= disks` means a missing id.
#[derive(Debug, Clone)]
struct Case {
    disks: usize,
    picks: Vec<usize>,
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = (2usize..=6).prop_flat_map(|disks| {
        proptest::collection::vec(0..disks + 2, 1..10).prop_map(move |picks| Case { disks, picks })
    });
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p12");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p12-test-secret-0123456789abcdef"),
        ])
        .create()
}

fn scratch_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-disk-p12")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

async fn create_local(name: &str) -> u64 {
    DiskRegistry::create(CreateDiskInput {
        name: name.to_string(),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: scratch_dir(),
        }),
    })
    .await
    .unwrap()
    .id
}

/// Number of rows flagged as default, and the id of one of them.
async fn defaults() -> (i64, Option<u64>) {
    let yes = true;
    let count = db::query!("SELECT COUNT(*) FROM storage_disks WHERE is_default = {yes}")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap();
    let id = db::query!("SELECT id FROM storage_disks WHERE is_default = {yes}")
        .scalar::<u64>()
        .await
        .unwrap();
    (count, id)
}

#[test]
fn set_default_always_leaves_exactly_one_default() {
    let app = application();
    let cases = cases();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, case) in cases.iter().enumerate() {
                let mut ids = Vec::new();
                for i in 0..case.disks {
                    ids.push(create_local(&format!("p12-{n}-{i}")).await);
                }
                let (count, mut expected) = defaults().await;
                assert_eq!(count, 1, "case {n}: initial state");

                for &pick in &case.picks {
                    let target = ids.get(pick).copied().unwrap_or(MISSING_BASE + pick as u64);
                    let result = DiskRegistry::set_default(target).await;
                    if pick < ids.len() {
                        result.unwrap_or_else(|e| panic!("case {n} {case:?}: {e:?}"));
                        expected = Some(target);
                    } else {
                        assert!(matches!(result, Err(DiskError::NotFound)), "case {n}: {result:?}");
                    }
                    assert_eq!(defaults().await, (1, expected), "case {n} {case:?} after pick {pick}");
                }
            }

            // Concurrent calls still leave exactly one default.
            let mut ids = Vec::new();
            for i in 0..5 {
                ids.push(create_local(&format!("p12-conc-{i}")).await);
            }
            let results = tokio::join!(
                DiskRegistry::set_default(ids[0]),
                DiskRegistry::set_default(ids[1]),
                DiskRegistry::set_default(ids[2]),
                DiskRegistry::set_default(ids[3]),
                DiskRegistry::set_default(ids[4]),
            );
            let outcomes = [results.0, results.1, results.2, results.3, results.4];
            let succeeded: Vec<u64> = outcomes
                .iter()
                .zip(&ids)
                .filter(|(r, _)| r.is_ok())
                .map(|(_, &id)| id)
                .collect();
            assert!(!succeeded.is_empty(), "no concurrent call succeeded: {outcomes:?}");
            let (count, winner) = defaults().await;
            assert_eq!(count, 1, "concurrent calls: {outcomes:?}");
            assert!(succeeded.contains(&winner.unwrap()), "{outcomes:?} winner {winner:?}");
        }));
}
