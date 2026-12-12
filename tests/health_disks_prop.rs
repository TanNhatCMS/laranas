//! Property 12: the storage-disk health check fails exactly when an enabled disk
//! is offline (Requirement 5.13). The failure message lists disk names only,
//! never the `config` JSON.
//!
//! Cases are drawn up front with a proptest `TestRunner` and looped inside one
//! rolled-back transaction (see `tests/support/mod.rs`). Each case creates its own
//! disks and asserts on the names it owns.

mod support;

use std::collections::BTreeSet;

use app::models::StorageDisk;
use app::modules::health::StorageDisksCheck;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use spatie_health::integration::{Cache, SystemClock, blocking};
use spatie_health::{Check, CheckResult, Context, Status};

const CASES: u32 = 40;

#[derive(Debug, Clone)]
struct DiskSpec {
    enabled: bool,
    status: &'static str,
}

fn disk_spec() -> impl Strategy<Value = DiskSpec> {
    (
        any::<bool>(),
        prop_oneof![Just("online"), Just("degraded"), Just("offline")],
    )
        .prop_map(|(enabled, status)| DiskSpec { enabled, status })
}

fn cases() -> Vec<Vec<DiskSpec>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = prop::collection::vec(disk_spec(), 0..6);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

async fn run_check() -> laravel::Result<CheckResult> {
    blocking(|| {
        let config = laravel::config();
        let cache = Cache::new(laravel::cache::manager().default_store()?)?;
        let context = Context {
            config: &config,
            cache: &cache,
            clock: &SystemClock,
        };
        StorageDisksCheck.run(&context)
    })
    .await
}

fn offline_names(result: &CheckResult) -> BTreeSet<String> {
    result.meta["offline_disks"]
        .as_array()
        .expect("offline_disks array")
        .iter()
        .map(|name| name.as_str().expect("name").to_string())
        .collect()
}

// Feature: spatie-rust-libs-integration, Property 12: The storage-disk health check fails exactly when an enabled disk is offline
// **Validates: Requirements 5.13**
#[laravel::test]
async fn disk_check_fails_exactly_when_an_enabled_disk_is_offline(_app: Application) -> laravel::Result<()> {
    let cases = cases();
    for (index, specs) in cases.iter().enumerate() {
        let secret = format!("SECRET-{}", uuid::Uuid::new_v4());
        let mut expected = BTreeSet::new();
        let mut others = BTreeSet::new();
        for spec in specs {
            let mut factory = StorageDisk::factory().state({
                let secret = secret.clone();
                move |disk, _| disk.config(serde_json::json!({ "mount_path": "x", "secret_key": secret }))
            });
            factory = match spec.status {
                "offline" => factory.offline(),
                "degraded" => factory.state(|disk, _| disk.health_status("degraded")),
                _ => factory,
            };
            if !spec.enabled {
                factory = factory.disabled();
            }
            let disk = factory.create().await?;
            if spec.enabled && spec.status == "offline" {
                expected.insert(disk.name.clone());
            } else {
                others.insert(disk.name.clone());
            }
        }

        let result = run_check().await?;
        let reported = offline_names(&result);
        let owned_reported: BTreeSet<String> = reported
            .iter()
            .filter(|n| expected.contains(*n) || others.contains(*n))
            .cloned()
            .collect();
        assert_eq!(owned_reported, expected, "case {index}: {specs:?}");

        // Fails exactly when some enabled disk is offline (nothing else is seeded offline).
        let any_offline = !reported.is_empty();
        assert_eq!(result.status == Status::Failed, any_offline, "case {index}: {specs:?}");
        if !expected.is_empty() {
            assert_eq!(result.status, Status::Failed, "case {index}: {specs:?}");
        }

        if result.status == Status::Failed {
            for name in &expected {
                assert!(
                    result.notification_message.contains(name.as_str()),
                    "case {index}: {name} missing"
                );
            }
            for name in &others {
                assert!(
                    !result.notification_message.contains(name.as_str()),
                    "case {index}: {name} listed"
                );
            }
            let rendered = format!(
                "{} {} {}",
                result.notification_message, result.short_summary, result.meta
            );
            assert!(!rendered.contains(&secret), "case {index}: config leaked");
            assert!(!rendered.contains("mount_path"), "case {index}: config leaked");
            assert!(!rendered.contains("secret_key"), "case {index}: config leaked");
        } else {
            assert_eq!(result.status, Status::Ok, "case {index}");
        }
    }
    Ok(())
}
