//! `DiskRegistry::rescan` on a local disk in a temp dir and temporary SQLite (Req 6.7).
use std::path::{Path, PathBuf};

use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskError, DiskRegistry, LocalDiskConfig};
use laravel::db;

fn application() -> laravel::Application {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-rescan");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-rescan-test-secret-0123456789"),
        ])
        .create()
}

fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir()
        .join("laranas-disk-rescan-it")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn put(root: &Path, rel: &str) {
    let full = root.join(rel);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, b"data").unwrap();
}

async fn create_local(name: &str, root: &Path) -> u64 {
    DiskRegistry::create(CreateDiskInput {
        name: name.to_string(),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: root.to_string_lossy().into_owned(),
        }),
    })
    .await
    .unwrap()
    .id
}

/// Returns `(user_id, folder_id)` shared by the inserted files.
async fn owner() -> (u64, u64) {
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('T', 'rescan', 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ('rescan', NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let user = db::query!("SELECT id FROM users WHERE username = 'rescan'")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    let folder = db::query!("SELECT id FROM folders WHERE name = 'rescan'")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    (user, folder)
}

async fn insert_file(owner: (u64, u64), path: &str, disk_id: Option<u64>) -> u64 {
    let (user_id, folder_id) = owner;
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, disk_id, created_at, updated_at) \
         VALUES ({path}, {path}, 'file', '4', {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    db::query!("SELECT id FROM files WHERE path = {path}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap()
}

async fn insert_version(owner: (u64, u64), file_id: u64, path: &str) {
    let user_id = owner.0;
    db::query!(
        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
         VALUES ({file_id}, 1, '4', 'h', {path}, {user_id})"
    )
    .insert()
    .await
    .unwrap();
}

async fn file_rows() -> Vec<(u64, String)> {
    db::query!("SELECT id, path FROM files ORDER BY id")
        .select()
        .await
        .unwrap()
        .iter()
        .map(|r| (r.try_get::<u64>("id").unwrap(), r.try_get::<String>("path").unwrap()))
        .collect()
}

fn listing(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, base, out);
            } else {
                out.push(path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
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
fn reports_orphans_skips_system_prefixes_and_changes_nothing() {
    run(async || {
        let root = scratch_dir();
        let disk_id = create_local("Rescan A", &root).await;
        let owner = owner().await;

        put(&root, "files/ok.txt");
        put(&root, "files/stray.txt");
        put(&root, "files/sub/stray2.txt");
        put(&root, ".laranas-health/probe.txt");
        put(&root, ".laranas-probe/probe.txt");
        let ok = insert_file(owner, "files/ok.txt", Some(disk_id)).await;
        let lost = insert_file(owner, "files/lost.txt", Some(disk_id)).await;
        // Belongs to another disk: must not be reported.
        let other = create_local("Rescan A2", &scratch_dir()).await;
        insert_file(owner, "files/other-disk.txt", Some(other)).await;

        let rows_before = file_rows().await;
        let disk_before = listing(&root);

        let report = DiskRegistry::rescan(disk_id).await.unwrap();

        assert_eq!(report.orphan_db.len(), 1);
        assert_eq!(report.orphan_db[0].id, lost);
        assert_eq!(report.orphan_db[0].path, "files/lost.txt");
        assert_ne!(report.orphan_db[0].id, ok);
        assert_eq!(
            report.orphan_disk,
            vec!["files/stray.txt".to_string(), "files/sub/stray2.txt".to_string()]
        );

        assert_eq!(file_rows().await, rows_before);
        assert_eq!(listing(&root), disk_before);
    });
}

#[test]
fn version_object_on_disk_is_not_an_orphan() {
    run(async || {
        let root = scratch_dir();
        let disk_id = create_local("Rescan B", &root).await;
        let owner = owner().await;

        put(&root, "files/current.txt");
        put(&root, "files/current.v1.txt");
        let file_id = insert_file(owner, "files/current.txt", Some(disk_id)).await;
        insert_version(owner, file_id, "files/current.v1.txt").await;

        let report = DiskRegistry::rescan(disk_id).await.unwrap();
        assert!(report.orphan_db.is_empty(), "{report:?}");
        assert!(report.orphan_disk.is_empty(), "{report:?}");
    });
}

#[test]
fn default_disk_includes_null_disk_id_rows() {
    run(async || {
        let root = scratch_dir();
        let disk_id = create_local("Rescan C", &root).await;
        DiskRegistry::set_default(disk_id).await.unwrap();
        let owner = owner().await;

        put(&root, "files/legacy.txt");
        insert_file(owner, "files/legacy.txt", None).await;
        let lost = insert_file(owner, "files/legacy-lost.txt", None).await;

        let report = DiskRegistry::rescan(disk_id).await.unwrap();
        assert_eq!(report.orphan_db.len(), 1);
        assert_eq!(report.orphan_db[0].id, lost);
        assert!(report.orphan_disk.is_empty(), "{report:?}");
    });
}

#[test]
fn empty_disk_and_unknown_disk() {
    run(async || {
        let root = scratch_dir();
        let disk_id = create_local("Rescan D", &root).await;
        let report = DiskRegistry::rescan(disk_id).await.unwrap();
        assert!(report.orphan_db.is_empty() && report.orphan_disk.is_empty());

        let err = DiskRegistry::rescan(disk_id + 9999).await.unwrap_err();
        assert!(matches!(err, DiskError::NotFound), "{err:?}");
    });
}
