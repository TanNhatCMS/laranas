//! Property 21: `DiskRegistry::rescan` classifies orphans correctly and changes
//! no data (Requirement 6.7).
//!
//! Each case builds a fresh local disk in a temp dir plus a random mix of
//! objects: file rows present in both DB and disk, DB only, disk only, version
//! objects (`file_versions.storage_path`), objects under the system prefixes,
//! and rows owned by another disk or by `disk_id NULL`. `NULL` rows count only
//! when the scanned disk is the default one, so cases alternate between a
//! default and a non-default target. The report must equal an independent
//! reference model, and the `files`/`file_versions` tables and the directory
//! listing must be identical before and after.
//!
//! Inputs are generated up front with a proptest `TestRunner` (no shrinking).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A `files` row, with an object on disk iff `file_on_disk`.
    File,
    /// An object on disk with no row at all.
    DiskOnly,
    /// A `files` row (as in `File`) plus a `file_versions` row.
    Version,
    /// An object under `.laranas-health/` or `.laranas-probe/`.
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Target,
    /// `disk_id IS NULL`: belongs to the default disk only.
    Null,
    Other,
}

#[derive(Debug, Clone)]
struct Item {
    kind: Kind,
    owner: Owner,
    file_on_disk: bool,
    version_on_disk: bool,
}

#[derive(Debug, Clone)]
struct Case {
    default: bool,
    items: Vec<Item>,
}

fn item() -> impl Strategy<Value = Item> {
    (
        prop_oneof![
            4 => Just(Kind::File),
            2 => Just(Kind::DiskOnly),
            2 => Just(Kind::Version),
            1 => Just(Kind::System),
        ],
        prop_oneof![
            4 => Just(Owner::Target),
            2 => Just(Owner::Null),
            2 => Just(Owner::Other),
        ],
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(kind, owner, file_on_disk, version_on_disk)| Item {
            kind,
            owner,
            file_on_disk,
            version_on_disk,
        })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy =
        (any::<bool>(), proptest::collection::vec(item(), 0..12)).prop_map(|(default, items)| Case { default, items });
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p21");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p21-test-secret-0123456789abcdef"),
        ])
        .create()
}

fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir()
        .join("laranas-disk-p21")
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

async fn owner() -> (u64, u64) {
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('T', 'p21', 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ('p21', NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let user = db::query!("SELECT id FROM users WHERE username = 'p21'")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    let folder = db::query!("SELECT id FROM folders WHERE name = 'p21'")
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

async fn insert_version(user_id: u64, file_id: u64, path: &str) {
    db::query!(
        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
         VALUES ({file_id}, 1, '4', 'h', {path}, {user_id})"
    )
    .insert()
    .await
    .unwrap();
}

/// Full content of `files` and `file_versions`.
async fn tables() -> (Vec<(u64, String, u64)>, Vec<(u64, u64, String)>) {
    let files = db::query!("SELECT id, path, COALESCE(disk_id, 0) AS d FROM files ORDER BY id")
        .select()
        .await
        .unwrap()
        .iter()
        .map(|r| {
            (
                r.try_get::<u64>("id").unwrap(),
                r.try_get::<String>("path").unwrap(),
                r.try_get::<u64>("d").unwrap(),
            )
        })
        .collect();
    let versions = db::query!("SELECT id, file_id, storage_path FROM file_versions ORDER BY id")
        .select()
        .await
        .unwrap()
        .iter()
        .map(|r| {
            (
                r.try_get::<u64>("id").unwrap(),
                r.try_get::<u64>("file_id").unwrap(),
                r.try_get::<String>("storage_path").unwrap(),
            )
        })
        .collect();
    (files, versions)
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

#[test]
fn rescan_reports_exact_orphans_and_changes_nothing() {
    let app = application();
    let cases = cases();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let owner = owner().await;
            // Stands in for "another disk" and holds the default flag when the target is not default.
            let anchor = create_local("p21-anchor", &scratch_dir()).await;

            for (n, case) in cases.iter().enumerate() {
                let root = scratch_dir();
                let target = create_local(&format!("p21-{n}"), &root).await;
                DiskRegistry::set_default(if case.default { target } else { anchor })
                    .await
                    .unwrap();

                // Reference model, built while the fixtures are created.
                let mut on_disk = BTreeSet::new();
                let mut known = BTreeSet::new();
                let mut expected_db = Vec::new();

                for (i, it) in case.items.iter().enumerate() {
                    let path = format!("files/c{n}/p{i}.txt");
                    let vpath = format!("files/c{n}/p{i}.v1.txt");
                    let disk_id = match it.owner {
                        Owner::Target => Some(target),
                        Owner::Null => None,
                        Owner::Other => Some(anchor),
                    };
                    let in_scope = match it.owner {
                        Owner::Target => true,
                        Owner::Null => case.default,
                        Owner::Other => false,
                    };
                    match it.kind {
                        Kind::DiskOnly => {
                            put(&root, &path);
                            on_disk.insert(path);
                        }
                        Kind::System => {
                            let prefix = if it.file_on_disk {
                                ".laranas-health"
                            } else {
                                ".laranas-probe"
                            };
                            put(&root, &format!("{prefix}/c{n}/p{i}.txt"));
                        }
                        Kind::File | Kind::Version => {
                            let id = insert_file(owner, &path, disk_id).await;
                            if it.file_on_disk {
                                put(&root, &path);
                                on_disk.insert(path.clone());
                            }
                            if it.kind == Kind::Version {
                                insert_version(owner.0, id, &vpath).await;
                                if it.version_on_disk {
                                    put(&root, &vpath);
                                    on_disk.insert(vpath.clone());
                                }
                                if in_scope {
                                    known.insert(vpath);
                                }
                            }
                            if in_scope {
                                if !it.file_on_disk {
                                    expected_db.push((id, path.clone()));
                                }
                                known.insert(path);
                            }
                        }
                    }
                }
                let expected_disk: Vec<String> = on_disk.difference(&known).cloned().collect();

                let tables_before = tables().await;
                let listing_before = listing(&root);

                let report = DiskRegistry::rescan(target).await.unwrap();

                let mut got_db: Vec<(u64, String)> = report.orphan_db.iter().map(|e| (e.id, e.path.clone())).collect();
                got_db.sort();
                expected_db.sort();
                let mut got_disk = report.orphan_disk.clone();
                got_disk.sort();
                assert_eq!(got_db, expected_db, "case {n} orphan_db: {case:?}");
                assert_eq!(got_disk, expected_disk, "case {n} orphan_disk: {case:?}");
                assert_eq!(tables().await, tables_before, "case {n}: tables changed");
                assert_eq!(listing(&root), listing_before, "case {n}: directory changed");

                // Rows with disk_id NULL belong to whichever disk is default; park them
                // on the anchor so later cases start without stray NULL rows.
                db::query!("UPDATE files SET disk_id = {anchor} WHERE disk_id IS NULL")
                    .update()
                    .await
                    .unwrap();
            }
        }));
}
