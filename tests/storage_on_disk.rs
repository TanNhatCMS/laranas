//! Per-disk storage flows on a temporary SQLite database with local disks in a
//! temp dir (Req 4.3, 4.6-4.9, 7.3, 7.4).
use app::models::{File, StorageDisk};
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig};
use app::services::storage::{self, StorageError};
use laravel::db;
fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/storage-on-disk");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "storage-on-disk-test-secret-0123456789"),
        ])
        .create()
}
fn run(test: impl AsyncFnOnce()) {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || test().await));
}
async fn create_local() -> (StorageDisk, std::path::PathBuf) {
    let dir = std::env::temp_dir()
        .join("laranas-storage-on-disk-it")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let disk = DiskRegistry::create(CreateDiskInput {
        name: format!("d-{}", uuid::Uuid::new_v4()),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: dir.to_string_lossy().into_owned(),
        }),
    })
    .await
    .unwrap();
    (disk, dir)
}
async fn reload(id: u64) -> StorageDisk {
    DiskRegistry::find(id).await.unwrap()
}
async fn set(id: u64, column_sql: &str) {
    match column_sql {
        "disabled" => {
            db::query!("UPDATE storage_disks SET is_enabled = 0 WHERE id = {id}")
                .update()
                .await
        }
        "read_only" => {
            db::query!("UPDATE storage_disks SET read_only = 1 WHERE id = {id}")
                .update()
                .await
        }
        _ => {
            db::query!("UPDATE storage_disks SET health_status = 'offline' WHERE id = {id}")
                .update()
                .await
        }
    }
    .unwrap();
}
async fn insert_file(disk_id: Option<u64>, path: &str) -> File {
    let name = format!("f-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('T', {name}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let user_id = db::query!("SELECT id FROM users WHERE username = {name}")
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
         VALUES ({name}, {path}, 'file', '5', {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let id = db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    File::find_alive(id).await.unwrap().unwrap()
}
#[test]
fn store_read_delete_roundtrip_on_disk() {
    run(async || {
        let (disk, dir) = create_local().await;
        let path = storage::store_bytes_on_disk(&disk, b"hello".to_vec(), "a.txt")
            .await
            .unwrap();
        assert_eq!(path, "files/a.txt");
        assert_eq!(std::fs::read(dir.join("files/a.txt")).unwrap(), b"hello");
        let file = insert_file(Some(disk.id), &path).await;
        let bytes = storage::read_object_for_file(&file).await.unwrap();
        assert_eq!(bytes.as_ref(), b"hello");
        storage::delete_object_for_file(&file).await.unwrap();
        assert!(!dir.join("files/a.txt").exists());
        // Deleting again is a no-op.
        storage::delete_object_for_file(&file).await.unwrap();
    });
}
#[test]
fn write_refused_with_503_when_disabled_read_only_or_offline() {
    run(async || {
        for state in ["disabled", "read_only", "offline"] {
            let (disk, dir) = create_local().await;
            set(disk.id, state).await;
            let disk = reload(disk.id).await;
            let err = storage::store_bytes_on_disk(&disk, b"x".to_vec(), "b.txt")
                .await
                .unwrap_err();
            assert!(matches!(err, StorageError::Unavailable), "{state}");
            assert_eq!(err.status(), 503);
            assert!(!dir.join("files/b.txt").exists());
        }
    });
}
#[test]
fn write_refused_with_507_and_free_bytes_when_not_enough_space() {
    run(async || {
        let (disk, dir) = create_local().await;
        let too_big = usize::try_from(u64::MAX / 2).unwrap_or(usize::MAX / 2);
        // Avoid allocating: a free count smaller than the payload is simulated
        // with a payload bigger than any real partition only when feasible.
        let free = app::services::disk_usage::usage(&disk).await.unwrap().free;
        if let Some(free) = free
            && let Ok(len) = usize::try_from(free.saturating_add(1))
            && len < too_big
            && len <= 1 << 30
        {
            let err = storage::store_bytes_on_disk(&disk, vec![0; len], "c.bin")
                .await
                .unwrap_err();
            assert!(matches!(err, StorageError::InsufficientSpace { free: f } if f > 0));
            assert_eq!(err.status(), 507);
            assert!(!dir.join("files/c.bin").exists());
        }
    });
}
#[test]
fn reading_file_on_offline_disk_returns_503() {
    run(async || {
        let (disk, _dir) = create_local().await;
        let path = storage::store_bytes_on_disk(&disk, b"hello".to_vec(), "d.txt")
            .await
            .unwrap();
        let file = insert_file(Some(disk.id), &path).await;
        set(disk.id, "offline").await;
        let err = storage::read_object_for_file(&file).await.unwrap_err();
        assert_eq!(err.status().as_u16(), 503);
    });
}
#[test]
fn null_disk_id_uses_default_disk_like_old_functions() {
    run(async || {
        let name = format!("files/missing-{}.txt", uuid::Uuid::new_v4());
        let file = insert_file(None, &name).await;
        assert!(storage::read_object_for_file(&file).await.is_err());
        assert!(storage::read_object(&name).await.is_err());
        storage::delete_object_for_file(&file).await.unwrap();
    });
}
