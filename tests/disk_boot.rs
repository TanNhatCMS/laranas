//! Boot loading of Storage_Disks as framework disks (Req 7.1, 7.2, 7.3).
use app::models::StorageDisk;
use app::services::disk_registry::{
    CreateDiskInput, DiskConfig, DiskRegistry, FrameworkDisks, LocalDiskConfig, UpdateDiskInput, ensure_default_disk,
    framework_disk_name, sync_default_disk,
};
use laravel::container;
use laravel::db;

fn sqlite_url(dir: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    )
}

fn run(app: laravel::Application, test: impl AsyncFnOnce()) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || test().await));
}

/// Migrated application (`refresh_database`), as the other feature tests use.
fn migrated(test: impl AsyncFnOnce()) {
    let url = sqlite_url("target/disk-boot");
    let app = app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-boot-test-secret-0123456789"),
        ])
        .create();
    run(app, test);
}

fn scratch_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-disk-boot-it")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

async fn create_local(name: &str) -> StorageDisk {
    DiskRegistry::create(CreateDiskInput {
        name: name.to_string(),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: scratch_dir(),
        }),
    })
    .await
    .unwrap()
}

async fn registered() -> Vec<String> {
    container::resolve::<FrameworkDisks>().await.unwrap().names()
}

#[test]
fn boot_registers_default_disk_and_keeps_existing_tests_intact() {
    migrated(async || {
        let yes = true;
        let default_id = db::query!("SELECT id FROM storage_disks WHERE is_default = {yes}")
            .scalar::<u64>()
            .await
            .unwrap()
            .expect("default disk");
        assert_eq!(registered().await, [framework_disk_name(default_id)]);
        // A second call does not create another Default_Disk.
        assert!(!ensure_default_disk().await.unwrap());
        let count = db::query!("SELECT COUNT(*) FROM storage_disks")
            .scalar::<i64>()
            .await
            .unwrap();
        assert_eq!(count, Some(1));
    });
}

#[test]
fn only_enabled_disks_are_registered_as_disk_id() {
    migrated(async || {
        let enabled = create_local("Enabled").await;
        let disabled = create_local("Disabled").await;
        DiskRegistry::update(
            None,
            disabled.id,
            UpdateDiskInput {
                is_enabled: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        container::resolve::<FrameworkDisks>()
            .await
            .unwrap()
            .reload()
            .await
            .unwrap();

        let names = registered().await;
        assert!(names.contains(&framework_disk_name(enabled.id)));
        assert!(!names.contains(&framework_disk_name(disabled.id)));
        let manager = container::resolve::<FrameworkDisks>()
            .await
            .unwrap()
            .manager()
            .expect("manager loaded");
        assert!(manager.disk(&framework_disk_name(enabled.id)).is_ok());
        assert!(manager.disk(&framework_disk_name(disabled.id)).is_err());
    });
}

#[test]
fn unmigrated_database_boots_without_panic() {
    let url = sqlite_url("target/disk-boot");
    let app = app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SESSION_DRIVER", "memory"),
            ("WORKFLOW_STORE", "memory"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-boot-test-secret-0123456789"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
            ("PERMISSION_GUARD", "api"),
            ("PERMISSION_TEAMS", "false"),
        ])
        .create();
    run(app, async || {
        assert!(registered().await.is_empty());
    });
}

#[test]
fn default_disk_row_follows_filesystem_disk() {
    migrated(async || {
        ensure_default_disk().await.unwrap();
        assert_eq!(sync_default_disk().await.unwrap(), None, "seeded row already matches");
        let seeded = StorageDisk::query()
            .filter(StorageDisk::is_default.eq(true))
            .first()
            .await
            .unwrap()
            .expect("default disk");

        // Seeded while `.env` still pointed somewhere else.
        db::table("storage_disks")
            .filter(db::col("id").eq(seeded.id))
            .update(db::values! {
                name: "s3",
                driver: "s3",
                config: serde_json::json!({ "bucket": "old", "credentials_from_env": true }),
            })
            .await
            .unwrap();
        assert_eq!(sync_default_disk().await.unwrap(), Some(seeded.id));
        let synced = StorageDisk::find(seeded.id).await.unwrap().expect("default disk");
        assert_eq!(synced.driver, seeded.driver);
        assert_eq!(synced.config, seeded.config);
        assert_eq!(synced.name, seeded.name, "seed name follows the driver");

        // A name the admin chose is kept.
        db::table("storage_disks")
            .filter(db::col("id").eq(seeded.id))
            .update(db::values! { name: "Kho chính", driver: "s3" })
            .await
            .unwrap();
        sync_default_disk().await.unwrap();
        let renamed = StorageDisk::find(seeded.id).await.unwrap().expect("default disk");
        assert_eq!(renamed.name, "Kho chính");
        assert_eq!(renamed.driver, seeded.driver);
    });
}
