//! Property 15: reading, deleting and creating a version always act on the
//! file's own disk, including when `disk_id` is NULL (Req 4.8, 4.9).
//!
//! Several local disks live in temp dirs; `disk_id = NULL` goes through the
//! default disk, faked in memory with `storage::fake("local")`. Files are put
//! on random disks (the same relative path can exist on several disks), then
//! random reads, deletes and version creations run through
//! `storage::read_object_for_file` / `delete_object_for_file`, `file_disk` and
//! `FileVersionService::replace`. A model of every disk is compared with
//! directory snapshots (and the faked default disk) after each operation, so
//! any touch of another disk fails the test. A version is stored in the chunk
//! store: a chunk that is new is written to the file's own disk; one that
//! already exists (on any disk) is not written again.

use std::collections::BTreeMap;
use std::path::Path;

use app::models::File;
use app::services::chunk_store::{ChunkStore, chunk_path};
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig};
use app::services::file_disk;
use app::services::file_versions::{FileVersionService, hash_content};
use app::services::storage as storage_service;
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 30;

type Objects = BTreeMap<String, Vec<u8>>;

#[derive(Debug, Clone)]
enum Op {
    Read(usize),
    Delete(usize),
    Version(usize, Vec<u8>),
}

#[derive(Debug, Clone)]
struct Case {
    disks: usize,
    /// Disk index per file; `disks` means `disk_id = NULL`.
    files: Vec<(usize, Vec<u8>)>,
    ops: Vec<Op>,
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (2usize..=3).prop_flat_map(|disks| {
        let content = proptest::collection::vec(any::<u8>(), 0..24);
        proptest::collection::vec((0..=disks, content.clone()), 1..6).prop_flat_map(move |files| {
            let n = files.len();
            let op = prop_oneof![
                (0..n).prop_map(Op::Read),
                (0..n).prop_map(Op::Delete),
                ((0..n), content.clone()).prop_map(|(i, c)| Op::Version(i, c)),
            ];
            proptest::collection::vec(op, 1..10).prop_map(move |ops| Case {
                disks,
                files: files.clone(),
                ops,
            })
        })
    })
}

fn application() -> laravel::Application {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/storage-p15");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "storage-p15-test-secret-0123456789ab"),
        ])
        .create()
}

async fn seed_user_and_folder() -> (u64, u64) {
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
    let name = format!("d-{}", uuid::Uuid::new_v4());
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
    (user_id, folder_id)
}

async fn insert_file(disk_id: Option<u64>, path: &str, size: usize, user_id: u64, folder_id: u64) -> File {
    let name = format!("f-{}", uuid::Uuid::new_v4());
    let size = size.to_string();
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, disk_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'file', {size}, {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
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

fn walk(root: &Path, dir: &Path, out: &mut Objects) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(root, &path, out);
        } else {
            let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            out.insert(rel, std::fs::read(&path).unwrap());
        }
    }
}

fn snapshot(dir: &Path) -> Objects {
    let mut out = Objects::new();
    walk(dir, dir, &mut out);
    out
}

struct World {
    dirs: Vec<std::path::PathBuf>,
    /// Expected objects per disk; the last entry is the faked default disk.
    model: Vec<Objects>,
    /// Every path ever written to the default disk.
    default_paths: std::collections::BTreeSet<String>,
}

impl World {
    async fn verify(&self, step: &str) -> Result<(), String> {
        for (i, dir) in self.dirs.iter().enumerate() {
            let actual = snapshot(dir);
            if actual != self.model[i] {
                return Err(format!(
                    "{step}: disk {i} differs: actual {actual:?}, expected {:?}",
                    self.model[i]
                ));
            }
        }
        let default = self.model.last().unwrap();
        let disk = storage::default_disk().map_err(|e| e.to_string())?;
        for path in &self.default_paths {
            let exists = disk.exists(path).await.map_err(|e| e.to_string())?;
            match default.get(path) {
                Some(bytes) => {
                    let stored = disk.get(path).await.map_err(|e| format!("{step}: {e}"))?;
                    if !exists || stored.as_ref() != bytes.as_slice() {
                        return Err(format!("{step}: default disk object {path} is wrong"));
                    }
                }
                None if exists => return Err(format!("{step}: default disk still has {path}")),
                None => {}
            }
        }
        Ok(())
    }
}

fn scratch_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir()
        .join("laranas-storage-p15")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn check_case(case: &Case, user_id: u64, folder_id: u64) -> Result<(), String> {
    let e = |err: &dyn std::fmt::Display| err.to_string();
    let run = uuid::Uuid::new_v4().simple().to_string();
    let mut dirs = Vec::new();
    let mut ids = Vec::new();
    for _ in 0..case.disks {
        let dir = scratch_dir();
        let disk = DiskRegistry::create(CreateDiskInput {
            name: format!("p15-{}", uuid::Uuid::new_v4()),
            read_only: false,
            config: DiskConfig::Local(LocalDiskConfig {
                mount_path: dir.to_string_lossy().into_owned(),
            }),
        })
        .await
        .map_err(|err| format!("{err:?}"))?;
        dirs.push(dir);
        ids.push(disk.id);
    }
    let mut world = World {
        dirs,
        model: vec![Objects::new(); case.disks + 1],
        default_paths: Default::default(),
    };

    // Same relative path on every disk so a misrouted call is visible.
    let mut files = Vec::new();
    for (k, (disk, content)) in case.files.iter().enumerate() {
        let path = format!("files/{run}-{k}.bin");
        let disk_id = (*disk < case.disks).then(|| ids[*disk]);
        file_disk::put(disk_id, &path, Bytes::from(content.clone()))
            .await
            .map_err(|err| e(&err))?;
        world.model[*disk].insert(path.clone(), content.clone());
        if disk_id.is_none() {
            world.default_paths.insert(path.clone());
        }
        files.push(insert_file(disk_id, &path, content.len(), user_id, folder_id).await);
    }
    world.verify("setup").await?;

    for (n, op) in case.ops.iter().enumerate() {
        let step = format!("op #{n} {op:?}");
        match op {
            Op::Read(i) => {
                let (disk, _) = &case.files[*i];
                let path = files[*i].path.clone().unwrap();
                let expected = world.model[*disk].get(&path).cloned();
                let via_storage = storage_service::read_object_for_file(&files[*i]).await;
                let via_disk = file_disk::get(files[*i].disk_id, &path).await;
                match expected {
                    Some(bytes) => {
                        let a = via_storage.map_err(|err| format!("{step}: {err}"))?;
                        let b = via_disk.map_err(|err| format!("{step}: {err}"))?;
                        if a.as_ref() != bytes.as_slice() || b.as_ref() != bytes.as_slice() {
                            return Err(format!("{step}: read returned another object"));
                        }
                    }
                    None if via_storage.is_ok() || via_disk.is_ok() => {
                        return Err(format!("{step}: read of a deleted object succeeded"));
                    }
                    None => {}
                }
            }
            Op::Delete(i) => {
                let (disk, _) = &case.files[*i];
                let path = files[*i].path.clone().unwrap();
                if n % 2 == 0 {
                    storage_service::delete_object_for_file(&files[*i]).await
                } else {
                    file_disk::delete(files[*i].disk_id, &path).await
                }
                .map_err(|err| format!("{step}: {err}"))?;
                world.model[*disk].remove(&path);
            }
            Op::Version(i, content) => {
                let (disk, _) = &case.files[*i];
                let path = files[*i].path.clone().unwrap();
                let new_chunk = match world.model[*disk].get(&path) {
                    Some(old) if !old.is_empty() => {
                        let hash = hash_content(old);
                        let stored = ChunkStore::find(&hash).await.map_err(|err| format!("{step}: {err}"))?;
                        stored.is_none().then(|| chunk_path(&hash))
                    }
                    _ => None,
                };
                let result = FileVersionService::replace(&files[*i], Bytes::from(content.clone()), user_id, 100).await;
                match world.model[*disk].get(&path).cloned() {
                    Some(old) => {
                        let updated = result.map_err(|err| format!("{step}: {err:?}"))?;
                        if let Some(chunk) = new_chunk {
                            world.model[*disk].insert(chunk.clone(), old);
                            if *disk == case.disks {
                                world.default_paths.insert(chunk);
                            }
                        }
                        world.model[*disk].insert(path, content.clone());
                        files[*i] = updated;
                    }
                    None if result.is_ok() => return Err(format!("{step}: version of a deleted object succeeded")),
                    None => {}
                }
            }
        }
        world.verify(&step).await?;
    }
    Ok(())
}

// Feature: laranas-feature-proposals, Property 15: read/delete/version creation act on the file's own disk (also when disk_id is NULL)
// **Validates: Requirements 4.8, 4.9**
#[test]
fn read_delete_and_version_act_on_the_files_own_disk() {
    let mut runner = TestRunner::new(Config {
        failure_persistence: None,
        ..Config::with_cases(CASES)
    });
    let strategy = case_strategy();
    let cases: Vec<Case> = (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).unwrap().current())
        .collect();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let _disk = storage::fake("local").expect("fake local disk");
            let (user_id, folder_id) = seed_user_and_folder().await;
            for (n, case) in cases.iter().enumerate() {
                if let Err(message) = check_case(case, user_id, folder_id).await {
                    panic!("case #{n} {case:?}: {message}");
                }
            }
        }));
}
