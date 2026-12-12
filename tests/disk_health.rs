//! `DiskHealthService::check_one` on a local disk in a temp dir, using a
//! temporary SQLite database migrated with the application's migrations (Req 3.1-3.4).
use app::models::StorageDisk;
use app::services::disk_health::{DiskHealthService, HealthStatus};
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig};
use laravel::db::{self, col, values};

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-health");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-health-test-secret-0123456789"),
        ])
        .create()
}

fn scratch_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-disk-health-it")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

fn run(test: impl AsyncFnOnce()) {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || test().await));
}

#[test]
fn check_one_marks_local_disk_online_and_removes_probe_file() {
    run(async || {
        let mount = scratch_dir();
        let disk = DiskRegistry::create(CreateDiskInput {
            name: "Health Local".to_string(),
            read_only: false,
            config: DiskConfig::Local(LocalDiskConfig {
                mount_path: mount.clone(),
            }),
        })
        .await
        .unwrap();

        let id = disk.id;
        db::table("storage_disks")
            .filter(col("id").eq(id))
            .update(values! { health_status: "offline".to_string() })
            .await
            .unwrap();
        let stale = StorageDisk::find(id).await.unwrap().unwrap();
        assert_eq!(stale.health_status, "offline");

        let result = DiskHealthService::check_one(&stale).await.unwrap();
        assert_eq!(result.status, HealthStatus::Online);
        assert!(result.message.is_none());

        let fresh = StorageDisk::find(id).await.unwrap().unwrap();
        assert_eq!(fresh.health_status, "online");
        assert!(fresh.health_message.is_none());
        assert!(fresh.health_checked_at.is_some());

        let health_dir = std::path::Path::new(&mount).join(".laranas-health");
        if health_dir.exists() {
            let leftovers = std::fs::read_dir(&health_dir).unwrap().count();
            assert_eq!(leftovers, 0, "probe file must be removed");
        }
    });
}
