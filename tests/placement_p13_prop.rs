//! Property 13: `placement::choose_disk` follows the Placement_Rule priority
//! order (Requirements 4.3, 4.4, 4.5).
//!
//! Each case builds a random folder tree (1..4 roots under Home id 1, with
//! nested children), turns some roots into Shared_Drives, registers 1..3 extra
//! disks and adds random rules (by root folder, or by Shared_Drive). For every
//! folder of the tree `choose_disk` must return the disk picked by an
//! independent reference: rule on the root folder, else rule on the
//! Shared_Drive, else the Default_Disk.
//!
//! Inputs are generated up front with a proptest `TestRunner` (no shrinking).

use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig};
use app::services::placement::choose_disk;
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 20;
const HOME_FOLDER_ID: u64 = 1;

#[derive(Debug, Clone)]
struct RootSpec {
    is_drive: bool,
    /// Index into the case's disks for a rule on the root folder.
    folder_rule: Option<usize>,
    /// Index into the case's disks for a rule on the Shared_Drive (only used when `is_drive`).
    drive_rule: Option<usize>,
    /// `children[i]` is the parent of child `i`: 0 is the root, `j + 1` is child `j` (`j < i`).
    children: Vec<usize>,
}

#[derive(Debug, Clone)]
struct Case {
    disks: usize,
    roots: Vec<RootSpec>,
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = (1usize..=3).prop_flat_map(|disks| {
        let root = (
            any::<bool>(),
            proptest::option::of(0..disks),
            proptest::option::of(0..disks),
            proptest::collection::vec(any::<prop::sample::Index>(), 0..5),
        )
            .prop_map(|(is_drive, folder_rule, drive_rule, picks)| RootSpec {
                is_drive,
                folder_rule,
                drive_rule,
                children: picks.iter().enumerate().map(|(i, p)| p.index(i + 1)).collect(),
            });
        proptest::collection::vec(root, 1..=4).prop_map(move |roots| Case { disks, roots })
    });
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/placement-p13");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "placement-p13-test-secret-0123456789"),
        ])
        .create()
}

async fn create_disk(name: &str) -> u64 {
    let dir = std::env::temp_dir()
        .join("laranas-placement-p13")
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
    .id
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

/// Makes sure Home has id 1 (the parent of every root folder).
async fn ensure_home() {
    let exists = db::query!("SELECT id FROM folders WHERE id = {HOME_FOLDER_ID}")
        .scalar::<u64>()
        .await
        .unwrap();
    if exists.is_none() {
        assert_eq!(insert_folder("p13-home", None).await, HOME_FOLDER_ID);
    }
}

/// Reference model: root folder rule, then Shared_Drive rule, then Default_Disk.
fn expected_disk(root: &RootSpec, disks: &[u64], default_id: u64) -> u64 {
    if let Some(i) = root.folder_rule {
        disks[i]
    } else if let (true, Some(i)) = (root.is_drive, root.drive_rule) {
        disks[i]
    } else {
        default_id
    }
}

#[test]
fn choose_disk_follows_placement_rule_priority() {
    let app = application();
    let cases = cases();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            ensure_home().await;
            let default_id = default_disk_id().await;
            for (n, case) in cases.iter().enumerate() {
                let mut disks = Vec::new();
                for i in 0..case.disks {
                    disks.push(create_disk(&format!("p13-{n}-{i}")).await);
                }
                for (r, root) in case.roots.iter().enumerate() {
                    let root_id = insert_folder(&format!("p13-{n}-{r}"), Some(HOME_FOLDER_ID)).await;
                    let mut folders = vec![root_id];
                    for (c, &parent) in root.children.iter().enumerate() {
                        let id = insert_folder(&format!("p13-{n}-{r}-{c}"), Some(folders[parent])).await;
                        folders.push(id);
                    }
                    if let Some(i) = root.folder_rule {
                        insert_rule(Some(root_id), None, disks[i]).await;
                    }
                    if root.is_drive {
                        let drive_id = insert_drive(root_id).await;
                        if let Some(i) = root.drive_rule {
                            insert_rule(None, Some(drive_id), disks[i]).await;
                        }
                    }
                    let want = expected_disk(root, &disks, default_id);
                    for &folder in &folders {
                        let got = choose_disk(folder).await.unwrap().id;
                        assert_eq!(got, want, "case {n} root {r} folder {folder}: {case:?}");
                    }
                }
            }
        }));
}
