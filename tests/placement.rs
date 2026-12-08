//! `placement::choose_disk` on a temporary SQLite database migrated with the
//! application's migrations (Req 4.3-4.5).

use app::models::StorageDisk;
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig};
use app::services::placement::choose_disk;
use laravel::db;

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/placement");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "placement-test-secret-0123456789"),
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

async fn create_disk(name: &str) -> StorageDisk {
    let dir = std::env::temp_dir()
        .join("laranas-placement-it")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    DiskRegistry::create(CreateDiskInput {
        name: name.to_string(),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: dir.to_string_lossy().into_owned(),
        }),
    })
    .await
    .unwrap()
}

async fn default_disk_id() -> u64 {
    let yes = true;
    db::query!("SELECT id FROM storage_disks WHERE is_default = {yes}")
        .scalar::<u64>()
        .await
        .unwrap()
        .expect("default disk")
}

async fn insert_folder(name: &str, parent: Option<u64>) -> u64 {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, {parent}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap()
}

async fn insert_drive(root_folder_id: u64) -> u64 {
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
        "INSERT INTO shared_drives (name, root_folder_id, created_by, created_at, updated_at) \
         VALUES ('D', {root_folder_id}, {user_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    db::query!("SELECT id FROM shared_drives WHERE root_folder_id = {root_folder_id}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap()
}

async fn insert_rule(folder_id: Option<u64>, drive_id: Option<u64>, disk_id: u64) {
    db::query!(
        "INSERT INTO placement_rules (folder_id, shared_drive_id, disk_id, created_at, updated_at) \
         VALUES ({folder_id}, {drive_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
}

/// Home (id 1) > top > mid > leaf.
async fn tree(prefix: &str) -> (u64, u64, u64) {
    let home = insert_folder(&format!("{prefix}-home"), None).await;
    let top = insert_folder(&format!("{prefix}-top"), Some(home)).await;
    let mid = insert_folder(&format!("{prefix}-mid"), Some(top)).await;
    let leaf = insert_folder(&format!("{prefix}-leaf"), Some(mid)).await;
    (top, mid, leaf)
}

#[test]
fn falls_back_to_default_disk_without_rules() {
    run(async || {
        let default_id = default_disk_id().await;
        let (_, _, leaf) = tree("a").await;
        assert_eq!(choose_disk(leaf).await.unwrap().id, default_id);
        assert_eq!(choose_disk(999_999).await.unwrap().id, default_id);
    });
}

#[test]
fn root_folder_rule_applies_to_descendants() {
    run(async || {
        let disk = create_disk("by-folder").await;
        let (top, mid, leaf) = tree("b").await;
        insert_rule(Some(top), None, disk.id).await;
        for folder in [top, mid, leaf] {
            assert_eq!(choose_disk(folder).await.unwrap().id, disk.id);
        }
    });
}

#[test]
fn folder_rule_beats_shared_drive_rule() {
    run(async || {
        let by_folder = create_disk("folder-disk").await;
        let by_drive = create_disk("drive-disk").await;
        let (top, _, leaf) = tree("c").await;
        let drive = insert_drive(top).await;
        insert_rule(None, Some(drive), by_drive.id).await;
        assert_eq!(choose_disk(leaf).await.unwrap().id, by_drive.id);
        insert_rule(Some(top), None, by_folder.id).await;
        assert_eq!(choose_disk(leaf).await.unwrap().id, by_folder.id);
    });
}

#[test]
fn deleted_rule_disk_falls_back_to_default() {
    run(async || {
        let default_id = default_disk_id().await;
        let disk = create_disk("gone").await;
        let (top, _, leaf) = tree("d").await;
        insert_rule(Some(top), None, disk.id).await;
        let id = disk.id;
        // The FK has no ON DELETE action, so a real delete is blocked; defer the
        // check and observe the dangling rule inside the transaction, then roll back.
        let outcome = db::transaction(async |_tx| {
            db::query!("PRAGMA defer_foreign_keys = ON").update().await?;
            db::query!("DELETE FROM storage_disks WHERE id = {id}").update().await?;
            assert_eq!(choose_disk(leaf).await?.id, default_id);
            Err::<(), _>(laravel::Error::msg("rollback"))
        })
        .await;
        assert!(outcome.is_err());
    });
}
