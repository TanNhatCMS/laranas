//! Startup seeding of the Default_Disk and registering a disk that already
//! holds data (Req 6.6, 7.1).
use app::models::StorageDisk;
use app::services::disk_registry::{
    CreateDiskInput, DiskConfig, DiskRegistry, FrameworkDisks, LocalDiskConfig, ensure_default_disk,
    framework_disk_name,
};
use laravel::config::filesystems::{DiskConfig as FrameworkDiskConfig, Filesystems};
use laravel::container;
use laravel::db::{self, col};
use serde_json::Value;

fn sqlite_url() -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-boot-unit");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    )
}

fn migrated(extra: &[(&str, &str)], test: impl AsyncFnOnce()) {
    let url = sqlite_url();
    let mut envs = vec![
        ("DB_CONNECTION", "primary"),
        ("DATABASE_URL", url.as_str()),
        ("JWT_SECRET", "disk-boot-test-secret-0123456789"),
    ];
    envs.extend_from_slice(extra);
    let app = app::testing::configure().with_envs(envs).create();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || test().await));
}

async fn default_row() -> (u64, String, String, Value) {
    let yes = true;
    let id = db::query!("SELECT id FROM storage_disks WHERE is_default = {yes}")
        .scalar::<u64>()
        .await
        .unwrap()
        .expect("default disk");
    let disk = StorageDisk::find(id).await.unwrap().expect("row");
    (disk.id, disk.name, disk.driver, disk.config)
}
/// Boot (migration seed + `boot_disks`) already created the Default_Disk;
/// empty the table and seed again through `ensure_default_disk`.
async fn reseed_from_empty() -> (u64, String, String, Value) {
    db::table("storage_disks")
        .filter(col("id").gt(0))
        .delete()
        .await
        .unwrap();
    assert!(ensure_default_disk().await.unwrap());
    default_row().await
}

#[test]
fn boot_on_empty_db_seeds_local_default_disk_from_env() {
    migrated(&[("FILESYSTEM_DISK", "local")], async || {
        let (id, name, driver, config) = default_row().await;
        assert_eq!((name.as_str(), driver.as_str()), ("local", "local"));
        let root = match laravel::config().section::<Filesystems>().disks.get("local") {
            Some(FrameworkDiskConfig::Local(disk)) => disk.root.to_string_lossy().into_owned(),
            other => panic!("local disk expected, got {other:?}"),
        };
        assert_eq!(config["mount_path"], root);
        // The boot hook registered it as a framework disk.
        let names = container::resolve::<FrameworkDisks>().await.unwrap().names();
        assert_eq!(names, [framework_disk_name(id)]);

        let (_, name, driver, again) = reseed_from_empty().await;
        assert_eq!((name.as_str(), driver.as_str()), ("local", "local"));
        assert_eq!(again["mount_path"], root);
    });
}

#[test]
fn boot_on_empty_db_seeds_s3_default_disk_without_secret() {
    let envs = [
        ("FILESYSTEM_DISK", "s3"),
        ("AWS_ENDPOINT", "http://127.0.0.1:9000"),
        ("AWS_BUCKET", "laranas-unit"),
        ("AWS_DEFAULT_REGION", "us-east-1"),
        ("AWS_USE_PATH_STYLE_ENDPOINT", "true"),
        ("AWS_ACCESS_KEY_ID", "unit-access-key-id"),
        ("AWS_SECRET_ACCESS_KEY", "unit-secret-access-key"),
    ];
    migrated(&envs, async || {
        for (_, name, driver, config) in [default_row().await, reseed_from_empty().await] {
            assert_eq!((name.as_str(), driver.as_str()), ("s3", "s3"));
            assert_eq!(config["bucket"], "laranas-unit");
            assert_eq!(config["region"], "us-east-1");
            assert_eq!(config["endpoint"], "http://127.0.0.1:9000");
            assert_eq!(config["path_style"], true);
            assert_eq!(config["credentials_from_env"], true);
            let raw = config.to_string();
            assert!(!raw.contains("unit-access-key-id") && !raw.contains("unit-secret-access-key"));
            assert!(config.get("secret").is_none() && config.get("access_key").is_none());
        }
    });
}

#[test]
fn registering_local_disk_with_existing_files_creates_no_file_rows() {
    migrated(&[("FILESYSTEM_DISK", "local")], async || {
        let dir = std::env::temp_dir()
            .join("laranas-disk-boot-unit")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), b"alpha").unwrap();
        std::fs::write(dir.join("sub").join("b.bin"), [1u8, 2, 3]).unwrap();

        let before = db::query!("SELECT COUNT(*) FROM files").scalar::<i64>().await.unwrap();
        let disk = DiskRegistry::create(CreateDiskInput {
            name: "Has data".to_string(),
            read_only: false,
            config: DiskConfig::Local(LocalDiskConfig {
                mount_path: dir.to_string_lossy().into_owned(),
            }),
        })
        .await
        .unwrap();
        assert_eq!(disk.name, "Has data");

        let after = db::query!("SELECT COUNT(*) FROM files").scalar::<i64>().await.unwrap();
        assert_eq!(before, after);
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"alpha");
        assert_eq!(std::fs::read(dir.join("sub").join("b.bin")).unwrap(), [1u8, 2, 3]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    });
}
