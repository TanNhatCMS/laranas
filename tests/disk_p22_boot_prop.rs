//! Property test: boot registers only the enabled, valid Storage_Disks as
//! framework disks `disk_<id>` (Req 7.2).

use std::collections::BTreeSet;
use std::path::Path;

use app::services::disk_registry::{
    CreateDiskInput, DiskConfig, DiskRegistry, FrameworkDisks, LocalDiskConfig, UpdateDiskInput, framework_disk_name,
};
use laravel::container;
use laravel::db;
use laravel::model::create;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};

const CASES: u32 = 20;

#[derive(Debug, Clone)]
enum Kind {
    Valid,
    /// Config the boot hook must skip (empty mount_path, wrong type, unknown driver, S3 without bucket).
    Broken(u8),
}

#[derive(Debug, Clone)]
struct Spec {
    kind: Kind,
    enabled: bool,
}

fn spec() -> impl Strategy<Value = Spec> {
    (
        prop_oneof![3 => Just(None), 1 => (0u8..4).prop_map(Some)],
        any::<bool>(),
    )
        .prop_map(|(broken, enabled)| Spec {
            kind: broken.map_or(Kind::Valid, Kind::Broken),
            enabled,
        })
}

fn application() -> laravel::Application {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p22");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    );
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p22-test-secret-0123456789abcd"),
        ])
        .create()
}

fn scratch_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-disk-p22")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

fn broken_config(variant: u8) -> (&'static str, Value) {
    match variant {
        0 => ("local", json!({ "mount_path": "" })),
        1 => ("local", json!({ "mount_path": 5 })),
        2 => ("ftp", json!({})),
        _ => ("s3", json!({})),
    }
}

/// Seeds one disk; returns (id, mount_path when valid).
async fn seed(spec: &Spec) -> (u64, Option<String>) {
    match spec.kind {
        Kind::Valid => {
            let mount = scratch_dir();
            let disk = DiskRegistry::create(CreateDiskInput {
                name: format!("p22-{}", uuid::Uuid::new_v4()),
                read_only: false,
                config: DiskConfig::Local(LocalDiskConfig {
                    mount_path: mount.clone(),
                }),
            })
            .await
            .unwrap();
            if !spec.enabled {
                DiskRegistry::update(
                    None,
                    disk.id,
                    UpdateDiskInput {
                        is_enabled: Some(false),
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
            }
            (disk.id, Some(mount))
        }
        Kind::Broken(variant) => {
            let (driver, config) = broken_config(variant);
            let disk = create!(app::models::StorageDisk {
                name: format!("p22-broken-{}", uuid::Uuid::new_v4()),
                driver: driver.to_string(),
                config: config,
                is_default: false,
                is_enabled: spec.enabled,
                read_only: false,
                health_status: "online".to_string(),
                health_message: None,
                health_checked_at: None,
            })
            .await
            .unwrap();
            (disk.id, None)
        }
    }
}

async fn check(batch: &[Spec], model: &mut Vec<(u64, bool, Option<String>)>, default_name: &str) {
    for spec in batch {
        let (id, mount) = seed(spec).await;
        // Registered only if enabled and the config is valid.
        model.push((id, spec.enabled, mount));
    }

    let framework = container::resolve::<FrameworkDisks>().await.unwrap();
    framework.reload().await.unwrap();

    let expected: BTreeSet<String> = model
        .iter()
        .filter(|(_, enabled, mount)| *enabled && mount.is_some())
        .map(|(id, ..)| framework_disk_name(*id))
        .chain([default_name.to_string()])
        .collect();
    let names = framework.names();
    let actual: BTreeSet<String> = names.iter().cloned().collect();
    assert_eq!(names.len(), actual.len(), "duplicate names {names:?}");
    assert_eq!(actual, expected, "batch {batch:?}");

    let manager = framework.manager().expect("manager loaded");
    for (id, enabled, mount) in model.iter() {
        let name = framework_disk_name(*id);
        let (Some(mount), true) = (mount, *enabled) else {
            assert!(manager.disk(&name).is_err(), "{name} must not be registered");
            continue;
        };
        let disk = manager.disk(&name).unwrap_or_else(|e| panic!("{name}: {e}"));
        let key = format!("files/{}.txt", uuid::Uuid::new_v4());
        let body = format!("p22-{id}").into_bytes();
        disk.put(&key, body.clone()).await.unwrap();
        assert_eq!(&disk.get(&key).await.unwrap()[..], &body[..], "{name}");
        let physical = Path::new(mount).join(&key);
        assert_eq!(std::fs::read(&physical).unwrap(), body, "{name} wrote outside {mount}");
    }
}

// Feature: laranas-feature-proposals, Property 22: boot loads only enabled Storage_Disks as framework disks
// **Validates: Requirements 7.2**
#[test]
fn boot_registers_exactly_the_enabled_valid_disks() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let yes = true;
            let default_id = db::query!("SELECT id FROM storage_disks WHERE is_default = {yes}")
                .scalar::<u64>()
                .await
                .unwrap()
                .expect("default disk");
            let default_name = framework_disk_name(default_id);

            let mut runner = TestRunner::new(Config::with_cases(CASES));
            let strategy = proptest::collection::vec(spec(), 1..=4);
            let mut model = Vec::new();
            for _ in 0..CASES {
                let batch = strategy.new_tree(&mut runner).unwrap().current();
                check(&batch, &mut model, &default_name).await;
            }
        }));
}
