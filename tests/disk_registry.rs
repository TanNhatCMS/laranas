//! Main flows of `DiskRegistry` on a temporary SQLite database migrated with
//! the application's migrations (Req 1.4, 1.5, 1.7, 1.9-1.11, 6.1-6.6).

use app::models::StorageDisk;
use app::services::disk_registry::{
    CreateDiskInput, DiskConfig, DiskError, DiskRegistry, LocalDiskConfig, S3DiskConfig, UpdateDiskInput,
};
use laravel::db;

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
        .join("laranas-disk-registry-it")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

fn local_input(name: &str, mount_path: String) -> CreateDiskInput {
    CreateDiskInput {
        name: name.to_string(),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig { mount_path }),
    }
}

async fn create_local(name: &str) -> StorageDisk {
    DiskRegistry::create(local_input(name, scratch_dir())).await.unwrap()
}

async fn default_disk_id() -> u64 {
    let yes = true;
    db::query!("SELECT id FROM storage_disks WHERE is_default = {yes}")
        .scalar::<u64>()
        .await
        .unwrap()
        .expect("default disk")
}

async fn insert_file_on(disk_id: Option<u64>) -> u64 {
    let name = format!("f-{}", uuid::Uuid::new_v4());
    let user = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('T', {user}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let user_id = db::query!("SELECT id FROM users WHERE username = {user}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let folder_id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, disk_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '10', {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let file_id = db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    db::query!(
        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
         VALUES ({file_id}, 1, '5', 'h', 'v', {user_id})"
    )
    .insert()
    .await
    .unwrap();
    file_id
}

async fn disk_exists(id: u64) -> bool {
    db::query!("SELECT COUNT(*) FROM storage_disks WHERE id = {id}")
        .scalar::<i64>()
        .await
        .unwrap()
        == Some(1)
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
fn create_local_registers_without_scanning_and_rejects_bad_paths() {
    run(async || {
        let dir = scratch_dir();
        std::fs::write(std::path::Path::new(&dir).join("existing.txt"), b"x").unwrap();
        let disk = DiskRegistry::create(local_input("Local A", dir.clone())).await.unwrap();
        assert_eq!(disk.driver, "local");
        assert!(disk.is_enabled && !disk.is_default);
        let files: i64 = db::query!("SELECT COUNT(*) FROM files WHERE disk_id = {disk.id}")
            .scalar()
            .await
            .unwrap()
            .unwrap();
        assert_eq!(files, 0);

        let missing = std::path::Path::new(&dir)
            .join("missing")
            .to_string_lossy()
            .into_owned();
        let err = DiskRegistry::create(local_input("Bad", missing)).await.unwrap_err();
        assert!(matches!(err, DiskError::InvalidMountPath(_)), "{err:?}");
        let rows: i64 = db::query!("SELECT COUNT(*) FROM storage_disks")
            .scalar()
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rows, 2);
    });
}

#[test]
fn failed_s3_probe_creates_no_row() {
    run(async || {
        let before: i64 = db::query!("SELECT COUNT(*) FROM storage_disks")
            .scalar()
            .await
            .unwrap()
            .unwrap();
        let config = S3DiskConfig {
            bucket: "nope".into(),
            region: "us-east-1".into(),
            endpoint: Some("http://127.0.0.1:1".into()),
            path_style: true,
            public_url: None,
            access_key: None,
            secret_key_encrypted: None,
            credentials_from_env: false,
        };
        let err = DiskRegistry::create(CreateDiskInput {
            name: "S3".into(),
            read_only: false,
            config: DiskConfig::S3(config),
        })
        .await
        .unwrap_err();
        assert!(matches!(err, DiskError::ConnectionFailed(_)), "{err:?}");
        let after: i64 = db::query!("SELECT COUNT(*) FROM storage_disks")
            .scalar()
            .await
            .unwrap()
            .unwrap();
        assert_eq!(before, after);
    });
}

#[test]
fn update_changes_only_allowed_fields_and_logs() {
    run(async || {
        let disk = create_local("Before").await;
        let updated = DiskRegistry::update(
            None,
            disk.id,
            UpdateDiskInput {
                name: Some("After".into()),
                read_only: Some(true),
                ..UpdateDiskInput::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(updated.name, "After");
        assert!(updated.read_only);
        assert_eq!(updated.config, disk.config);
        let id = disk.id.to_string();
        let logs: i64 =
            db::query!("SELECT COUNT(*) FROM activity_log WHERE subject_id = {id} AND description = 'updated'")
                .scalar()
                .await
                .unwrap()
                .unwrap();
        assert_eq!(logs, 1);
    });
}

#[test]
fn update_locks_driver_mount_and_disable_when_disk_has_files() {
    run(async || {
        let disk = create_local("Busy").await;
        insert_file_on(Some(disk.id)).await;

        let err = DiskRegistry::update(
            None,
            disk.id,
            UpdateDiskInput {
                mount_path: Some(scratch_dir()),
                ..UpdateDiskInput::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, DiskError::DriverOrMountPathLocked), "{err:?}");

        let err = DiskRegistry::update(
            None,
            disk.id,
            UpdateDiskInput {
                driver: Some("s3".into()),
                ..UpdateDiskInput::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, DiskError::DriverOrMountPathLocked), "{err:?}");

        let err = DiskRegistry::update(
            None,
            disk.id,
            UpdateDiskInput {
                is_enabled: Some(false),
                ..UpdateDiskInput::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, DiskError::DisableHasFiles(1)), "{err:?}");
        assert!(StorageDisk::find(disk.id).await.unwrap().unwrap().is_enabled);
    });
}

#[test]
fn delete_rejects_files_and_default_and_keeps_physical_files() {
    run(async || {
        let busy = create_local("Busy").await;
        insert_file_on(Some(busy.id)).await;
        let err = DiskRegistry::delete(busy.id).await.unwrap_err();
        assert!(matches!(err, DiskError::HasFiles(1)), "{err:?}");
        assert!(disk_exists(busy.id).await);

        let err = DiskRegistry::delete(default_disk_id().await).await.unwrap_err();
        assert!(matches!(err, DiskError::IsDefault), "{err:?}");

        let dir = scratch_dir();
        let marker = std::path::Path::new(&dir).join("keep.txt");
        std::fs::write(&marker, b"x").unwrap();
        let empty = DiskRegistry::create(local_input("Empty", dir)).await.unwrap();
        DiskRegistry::delete(empty.id).await.unwrap();
        assert!(!disk_exists(empty.id).await);
        assert!(marker.exists());
    });
}

#[test]
fn set_default_keeps_exactly_one_default() {
    run(async || {
        let old_default = default_disk_id().await;
        let disk = create_local("New default").await;
        DiskRegistry::set_default(disk.id).await.unwrap();
        assert_eq!(default_disk_id().await, disk.id);
        let yes = true;
        let defaults: i64 = db::query!("SELECT COUNT(*) FROM storage_disks WHERE is_default = {yes}")
            .scalar()
            .await
            .unwrap()
            .unwrap();
        assert_eq!(defaults, 1);
        assert!(!StorageDisk::find(old_default).await.unwrap().unwrap().is_default);
        assert!(matches!(
            DiskRegistry::set_default(9999).await,
            Err(DiskError::NotFound)
        ));
    });
}

#[test]
fn default_disk_counts_files_with_null_disk_id() {
    run(async || {
        insert_file_on(None).await;
        let err = DiskRegistry::update(
            None,
            default_disk_id().await,
            UpdateDiskInput {
                is_enabled: Some(false),
                ..UpdateDiskInput::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, DiskError::DisableHasFiles(1)), "{err:?}");
    });
}

#[test]
fn list_hides_secret_and_config_for_manager() {
    run(async || {
        let secret = "list-test-super-secret";
        let mut s3 = S3DiskConfig {
            bucket: "b".into(),
            region: "us-east-1".into(),
            endpoint: None,
            path_style: false,
            public_url: None,
            access_key: Some("AK".into()),
            secret_key_encrypted: None,
            credentials_from_env: false,
        };
        s3.set_secret_key(secret).unwrap();
        // Written directly: creating through `create` would need a live S3.
        let config = DiskConfig::S3(s3).to_json();
        db::query!(
            "INSERT INTO storage_disks (name, driver, config, created_at, updated_at) \
             VALUES ('S3 listed', 's3', {config}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
        )
        .insert()
        .await
        .unwrap();

        let list = DiskRegistry::list_with_usage().await.unwrap();
        assert_eq!(list.len(), 2);
        let admin: Vec<String> = list.iter().map(|d| d.to_json(true).to_string()).collect();
        let manager: Vec<String> = list.iter().map(|d| d.to_json(false).to_string()).collect();
        assert!(
            admin
                .iter()
                .all(|j| !j.contains(secret) && !j.contains("secret_key_encrypted"))
        );
        assert!(admin.iter().any(|j| j.contains("\"has_secret\":true")));
        assert!(manager.iter().all(|j| !j.contains("\"config\"")));
    });
}
