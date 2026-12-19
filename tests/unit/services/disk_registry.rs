use app::services::disk_registry::*;
use std::path::{Path, PathBuf};

use laravel::crypt::{Cipher, Encrypter};
use serde_json::json;

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("laranas-disk-registry-tests")
        .join(format!("{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn encrypter() -> Encrypter {
    Encrypter::new([7u8; 32], Cipher::Aes256Cbc).unwrap()
}

#[test]
fn accepts_writable_dir_under_root() {
    let root = scratch_dir("root");
    let sub = root.join("a");
    std::fs::create_dir_all(&sub).unwrap();
    assert!(validate_mount_path_in(&sub, Some(&root)).is_ok());
    assert!(validate_mount_path_in(&sub, None).is_ok());
}

#[test]
fn rejects_missing_file_and_parent_dir() {
    let root = scratch_dir("reject");
    assert!(validate_mount_path_in(&root.join("missing"), None).is_err());

    let file = root.join("f.txt");
    std::fs::write(&file, b"x").unwrap();
    assert!(validate_mount_path_in(&file, None).is_err());

    let sub = root.join("a");
    std::fs::create_dir_all(&sub).unwrap();
    let dotdot = sub.join("..").join("a");
    assert!(validate_mount_path_in(&dotdot, None).is_err());
    assert!(validate_mount_path_in(Path::new(""), None).is_err());
}

#[test]
fn rejects_path_outside_root() {
    let root = scratch_dir("inside");
    let other = scratch_dir("outside");
    assert!(validate_mount_path_in(&other, Some(&root)).is_err());
}

#[test]
fn rejects_symlink_escaping_root() {
    let root = scratch_dir("symroot");
    let outside = scratch_dir("symtarget");
    let link = root.join("link");
    #[cfg(windows)]
    let created = std::os::windows::fs::symlink_dir(&outside, &link);
    #[cfg(unix)]
    let created = std::os::unix::fs::symlink(&outside, &link);
    if let Err(err) = created {
        eprintln!("SKIP: cannot create symlink here ({err}); needs Developer Mode/admin on Windows");
        return;
    }
    assert!(validate_mount_path_in(&link, Some(&root)).is_err());
}

#[test]
fn debug_masks_secret() {
    let mut config = S3DiskConfig {
        bucket: "b".into(),
        region: "us-east-1".into(),
        endpoint: None,
        path_style: false,
        public_url: None,
        access_key: Some("AKIA".into()),
        secret_key_encrypted: None,
        credentials_from_env: false,
    };
    config.secret_key_encrypted = Some(seal(&encrypter(), "super-secret").unwrap());
    let text = format!("{config:?} {:?}", DiskConfig::S3(config.clone()));
    assert!(text.contains("[redacted]"));
    assert!(!text.contains("super-secret"));
    let ciphertext = serde_json::to_value(config.secret_key_encrypted.as_ref().unwrap())
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    assert!(!text.contains(&ciphertext));

    let public = DiskConfig::S3(config).to_public_json().to_string();
    assert!(!public.contains("secret_key_encrypted"));
    assert!(!public.contains(&ciphertext));
    assert!(public.contains("\"has_secret\":true"));
}

#[test]
fn secret_round_trips_and_is_not_plaintext() {
    let enc = encrypter();
    let sealed = seal(&enc, "p@ss/word").unwrap();
    assert_ne!(serde_json::to_value(&sealed).unwrap(), json!("p@ss/word"));
    assert_eq!(open(&enc, &sealed).unwrap(), "p@ss/word");
    let other = Encrypter::new([9u8; 32], Cipher::Aes256Cbc).unwrap();
    assert!(open(&other, &sealed).is_err());
}

#[test]
fn deserializes_seeded_s3_config_with_credentials_from_env() {
    let value = json!({
        "bucket": "laranas",
        "region": "us-east-1",
        "endpoint": "http://127.0.0.1:9000",
        "path_style": true,
        "public_url": null,
        "credentials_from_env": true,
    });
    let DiskConfig::S3(s3) = DiskConfig::from_json("s3", &value).unwrap() else {
        panic!("expected s3");
    };
    assert_eq!(s3.bucket, "laranas");
    assert!(s3.path_style && s3.credentials_from_env);
    assert!(s3.secret_key_encrypted.is_none() && s3.public_url.is_none());
}

#[test]
fn deserializes_seeded_local_config_and_round_trips() {
    let value = json!({ "mount_path": "/data/disk1" });
    let config = DiskConfig::from_json("local", &value).unwrap();
    assert_eq!(
        config,
        DiskConfig::Local(LocalDiskConfig {
            mount_path: "/data/disk1".into()
        })
    );
    assert_eq!(DiskConfig::from_json("local", &config.to_json()).unwrap(), config);
    assert!(DiskConfig::from_json("ftp", &value).is_err());
}

#[test]
fn stored_s3_credentials_decrypt_with_given_key() {
    let enc = encrypter();
    let config = S3DiskConfig {
        bucket: "b".into(),
        region: "r".into(),
        endpoint: None,
        path_style: false,
        public_url: None,
        access_key: Some("AK".into()),
        secret_key_encrypted: Some(seal(&enc, "SK").unwrap()),
        credentials_from_env: false,
    };
    let creds = config.credentials(|s| open(&enc, s)).unwrap();
    assert_eq!(creds, Some(("AK".to_string(), "SK".to_string())));
}

// `probe_s3` needs a live RustFS/S3 and an app context; not covered here.

/// Bug condition exploration (storage-disks-tier-column-missing): the boot
/// failure warning in `boot_disks` must tell the operator to run
/// `cargo run -- migrate`. Reads the source because the message is inline.
/// Fails on unfixed code; passes once the warning names the migrate command.
#[test]
fn boot_failure_warning_mentions_migrate_command() {
    let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/services/disk_registry.rs"));
    let start = source.find("pub async fn boot_disks").expect("boot_disks present");
    let body = &source[start..];
    let warn_at = body.find("tracing::warn!").expect("boot_disks logs a warning");
    let warn_stmt = &body[warn_at..body[warn_at..].find(");").map_or(body.len(), |i| warn_at + i)];
    assert!(
        warn_stmt.contains("cargo run -- migrate"),
        "boot failure warning should mention `cargo run -- migrate`, got: {warn_stmt}"
    );
}
