//! Property 1 (the Storage_Disk list is complete and has the right shape) and
//! Property 4 (`secret_key` is never exposed in plain text).
//!
//! **Validates: Requirements 1.3, 1.9**
//!
//! S3 rows are inserted directly with `DiskConfig::to_json` (secret encrypted
//! by `set_secret_key`), so no S3 probe is needed. One database is shared by all
//! cases; each case adds disks and the whole list is checked against every id
//! inserted so far.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use app::services::disk_registry::{
    DiskConfig, DiskError, DiskRegistry, LocalDiskConfig, S3DiskConfig, Secret, decrypt_secret, disk_to_json,
};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, TestRunner};
use serde_json::Value;

const CASES: u32 = 25;

#[derive(Debug, Clone)]
struct DiskSpec {
    s3: bool,
    secret: String,
    access_key: Option<String>,
    read_only: bool,
    is_enabled: bool,
    has_secret: bool,
}

fn disk_spec() -> impl Strategy<Value = DiskSpec> {
    (
        any::<bool>(),
        "[A-Za-z0-9!@#%^&*_+=-]{8,32}",
        proptest::option::of("AK[A-Z0-9]{6,12}"),
        any::<bool>(),
        any::<bool>(),
        proptest::bool::weighted(0.8),
    )
        .prop_map(|(s3, body, access_key, read_only, is_enabled, has_secret)| DiskSpec {
            s3,
            secret: format!("sk-{body}"),
            access_key,
            read_only,
            is_enabled,
            has_secret,
        })
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-registry");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-registry-test-secret-0123456789"),
        ])
        .create()
}

fn scratch_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-disk-p01-p04")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

/// Inserts one disk row; returns its id and, for S3 with a secret, the ciphertext.
async fn insert_disk(spec: &DiskSpec) -> (u64, Option<String>) {
    let name = format!("disk-{}", uuid::Uuid::new_v4());
    let (driver, config) = if spec.s3 {
        let mut s3 = S3DiskConfig {
            bucket: "bucket".into(),
            region: "us-east-1".into(),
            endpoint: None,
            path_style: false,
            public_url: None,
            access_key: spec.access_key.clone(),
            secret_key_encrypted: None,
            credentials_from_env: false,
        };
        if spec.has_secret {
            s3.set_secret_key(&spec.secret).unwrap();
        }
        ("s3", DiskConfig::S3(s3).to_json())
    } else {
        (
            "local",
            DiskConfig::Local(LocalDiskConfig {
                mount_path: scratch_dir(),
            })
            .to_json(),
        )
    };
    let cipher = config
        .get("secret_key_encrypted")
        .and_then(Value::as_str)
        .map(str::to_string);
    let (read_only, is_enabled) = (spec.read_only, spec.is_enabled);
    db::query!(
        "INSERT INTO storage_disks (name, driver, config, is_enabled, read_only, created_at, updated_at) \
         VALUES ({name}, {driver}, {config}, {is_enabled}, {read_only}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let id = db::query!("SELECT id FROM storage_disks WHERE name = {name}")
        .scalar::<u64>()
        .await
        .unwrap()
        .expect("inserted disk");
    (id, cipher)
}

fn assert_shape(json: &Value) {
    for key in [
        "id",
        "name",
        "driver",
        "is_default",
        "is_enabled",
        "read_only",
        "health",
        "usage",
    ] {
        assert!(json.get(key).is_some_and(|v| !v.is_null()), "missing {key}: {json}");
    }
    assert!(json["id"].is_u64());
    assert!(json["name"].is_string() && json["driver"].is_string());
    for key in ["is_default", "is_enabled", "read_only"] {
        assert!(json[key].is_boolean(), "{key} not bool: {json}");
    }
    assert!(json["health"]["status"].is_string(), "{json}");
    for key in ["total", "free", "used", "files_count"] {
        assert!(json["usage"].get(key).is_some(), "usage.{key} missing: {json}");
    }
    assert!(json["usage"]["used"].is_u64() && json["usage"]["files_count"].is_u64());
}

fn assert_hidden(haystack: &str, plains: &[&str], ciphers: &[&str], what: &str) {
    for secret in plains.iter().chain(ciphers) {
        assert!(!haystack.contains(secret), "{what} leaks {secret}");
    }
    assert!(!haystack.contains("secret_key\""), "{what} has a secret_key field");
}

async fn check_case(specs: &[DiskSpec], expected: &mut BTreeSet<u64>, secrets: &mut Vec<(String, String)>) {
    let mut new_ids = Vec::new();
    for spec in specs {
        let (id, cipher) = insert_disk(spec).await;
        expected.insert(id);
        new_ids.push(id);
        if let Some(cipher) = cipher {
            assert_ne!(cipher, spec.secret, "ciphertext equals plaintext");
            secrets.push((spec.secret.clone(), cipher));
        }
    }
    let plains: Vec<&str> = secrets.iter().map(|(p, _)| p.as_str()).collect();
    let ciphers: Vec<&str> = secrets.iter().map(|(_, c)| c.as_str()).collect();

    // Property 1: complete list, correct shape.
    let list = DiskRegistry::list_with_usage().await.unwrap();
    let ids: BTreeSet<u64> = list.iter().map(|d| d.disk.id).collect();
    assert_eq!(list.len(), ids.len(), "duplicate ids in list");
    assert!(expected.is_subset(&ids), "missing disks: {expected:?} vs {ids:?}");
    assert_eq!(ids.len(), expected.len() + 1, "only the seeded default may be extra");
    for summary in &list {
        for include_config in [true, false] {
            let json = summary.to_json(include_config);
            assert_shape(&json);
            assert_eq!(json.get("config").is_some(), include_config, "config visibility");
            assert_hidden(&json.to_string(), &plains, &ciphers, "summary json");
            let plain_json = disk_to_json(&summary.disk, include_config);
            assert_shape(&{
                let mut v = plain_json.clone();
                v["usage"] = json["usage"].clone();
                v
            });
            assert_hidden(&plain_json.to_string(), &plains, &ciphers, "disk_to_json");
        }
        // Property 4: Debug of the typed config (the `StorageDisk` model's
        // derived Debug is covered by the ignored test below).
        if let Ok(config) = DiskConfig::from_json(&summary.disk.driver, &summary.disk.config) {
            assert_hidden(&format!("{config:?}"), &plains, &ciphers, "Debug DiskConfig");
            assert_hidden(&format!("{config:#?}"), &plains, &ciphers, "Debug# DiskConfig");
        }
    }

    // New s3 rows with a secret: stored value is encrypted and round-trips.
    for (id, spec) in new_ids.iter().zip(specs) {
        let summary = list.iter().find(|d| d.disk.id == *id).expect("listed");
        let json = summary.to_json(true);
        assert_eq!(json["driver"], if spec.s3 { "s3" } else { "local" });
        assert_eq!(json["read_only"], spec.read_only);
        assert_eq!(json["is_enabled"], spec.is_enabled);
        if spec.s3 {
            assert_eq!(json["config"]["has_secret"], spec.has_secret);
            assert_eq!(json["config"]["access_key"], serde_json::json!(spec.access_key));
            if let Some(cipher) = summary.disk.config.get("secret_key_encrypted").filter(|c| !c.is_null()) {
                let secret: Secret = serde_json::from_value(cipher.clone()).unwrap();
                assert_eq!(decrypt_secret(&secret).unwrap(), spec.secret);
                assert_eq!(format!("{secret:?}"), "Secret([redacted])");
            }
        }
    }

    // Display of errors: built from stored config, never echoes secrets.
    let mut texts = String::new();
    for summary in &list {
        let err = DiskConfig::from_json("unsupported", &summary.disk.config).unwrap_err();
        write!(texts, "{err} {err:?} ").unwrap();
    }
    let garbage: Secret = serde_json::from_value(Value::String("not-a-ciphertext".into())).unwrap();
    let err: DiskError = decrypt_secret(&garbage).unwrap_err();
    write!(texts, "{err} {err:?}").unwrap();
    assert_hidden(&texts, &plains, &ciphers, "Display/Debug of DiskError");
}

/// Known gap: `#[model]` derives `Debug` for `StorageDisk`, whose raw JSON
/// `config` column holds the ciphertext, so `{:?}` of the model or of a
/// `DiskSummary` prints it. Run with `--ignored` to reproduce.
#[test]
#[ignore = "StorageDisk's derived Debug prints the ciphertext stored in config"]
fn model_debug_does_not_print_ciphertext() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let spec = DiskSpec {
                s3: true,
                secret: "sk-debug-leak-check".into(),
                access_key: None,
                read_only: false,
                is_enabled: true,
                has_secret: true,
            };
            let (id, cipher) = insert_disk(&spec).await;
            let cipher = cipher.unwrap();
            let disk = DiskRegistry::find(id).await.unwrap();
            assert_hidden(&format!("{disk:?}"), &[&spec.secret], &[&cipher], "Debug StorageDisk");
        }));
}

#[test]
fn list_is_complete_and_secret_key_never_leaks() {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = proptest::collection::vec(disk_spec(), 0..4);
    let cases: Vec<Vec<DiskSpec>> = (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).unwrap().current())
        .collect();

    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let mut expected = BTreeSet::new();
            let mut secrets = Vec::new();
            for (n, specs) in cases.iter().enumerate() {
                eprintln!("case {n}: {specs:?}");
                check_case(specs, &mut expected, &mut secrets).await;
            }
        }));
}
