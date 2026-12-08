//! Property 11: an offline disk blocks exactly its own files and doesn't
//! affect other disks (Req 3.8).
//!
//! Several local disks (temp dirs) get a random `health_status`; files sit on
//! those disks or on the default disk (`disk_id = NULL`, faked in memory).
//! Reads through `storage::read_object_for_file` and `file_disk::get` must
//! fail with a Vietnamese 503 exactly when the file's disk is `offline`, and
//! return the stored bytes otherwise. Health changes of one disk are applied
//! in sequence, and every file on another disk must keep its previous result.

use std::path::Path;

use app::models::File;
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig};
use app::services::file_disk;
use app::services::messages;
use app::services::storage as storage_service;
use laravel::db;
use laravel::storage::{self, Bytes};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 30;
const STATES: [&str; 3] = ["online", "degraded", "offline"];

#[derive(Debug, Clone)]
struct Case {
    /// Initial state index (into `STATES`) per disk.
    states: Vec<usize>,
    /// Disk index per file; `states.len()` means `disk_id = NULL`.
    files: Vec<(usize, Vec<u8>)>,
    /// (disk, new state) changes applied one after another.
    changes: Vec<(usize, usize)>,
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (2usize..=4).prop_flat_map(|disks| {
        let content = proptest::collection::vec(any::<u8>(), 0..24);
        (
            proptest::collection::vec(0usize..3, disks),
            proptest::collection::vec((0..=disks, content), 1..8),
            proptest::collection::vec((0..disks, 0usize..3), 1..6),
        )
            .prop_map(|(states, files, changes)| Case { states, files, changes })
    })
}

fn application() -> laravel::Application {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/storage-p11");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "storage-p11-test-secret-0123456789ab"),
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

async fn set_health(disk_id: u64, state: &str) {
    db::table("storage_disks")
        .filter(db::col("id").eq(disk_id))
        .update(db::values! { health_status: state.to_string() })
        .await
        .unwrap();
}

fn scratch_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir()
        .join("laranas-storage-p11")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Reads one file both ways and checks it against the expectation.
/// Returns `true` when the read was served.
async fn read_result(file: &File, expect_offline: bool, content: &[u8], step: &str) -> Result<bool, String> {
    let path = file.path.clone().unwrap();
    let via_storage = storage_service::read_object_for_file(file).await;
    let via_disk = file_disk::get(file.disk_id, &path).await;
    if expect_offline {
        let err = via_storage
            .err()
            .ok_or(format!("{step}: offline file read via storage succeeded"))?;
        if err.status().as_u16() != 503 || !err.to_string().contains(&messages::disk_offline()) {
            return Err(format!(
                "{step}: storage error is not the Vietnamese 503: {err} ({})",
                err.status()
            ));
        }
        let err = via_disk
            .err()
            .ok_or(format!("{step}: offline file read via file_disk succeeded"))?;
        if err.status() != 503 || err.to_string() != messages::disk_offline() {
            return Err(format!("{step}: file_disk error is not the Vietnamese 503: {err}"));
        }
        Ok(false)
    } else {
        let a = via_storage.map_err(|e| format!("{step}: storage read failed: {e}"))?;
        let b = via_disk.map_err(|e| format!("{step}: file_disk read failed: {e}"))?;
        if a.as_ref() != content || b.as_ref() != content {
            return Err(format!("{step}: read returned wrong bytes"));
        }
        Ok(true)
    }
}

async fn check_case(case: &Case, user_id: u64, folder_id: u64) -> Result<(), String> {
    let run = uuid::Uuid::new_v4().simple().to_string();
    let n_disks = case.states.len();
    let mut ids = Vec::new();
    for _ in 0..n_disks {
        let disk = DiskRegistry::create(CreateDiskInput {
            name: format!("p11-{}", uuid::Uuid::new_v4()),
            read_only: false,
            config: DiskConfig::Local(LocalDiskConfig {
                mount_path: scratch_dir().to_string_lossy().into_owned(),
            }),
        })
        .await
        .map_err(|err| format!("{err:?}"))?;
        ids.push(disk.id);
    }

    // Write while every disk is online, then apply the random states.
    let mut files = Vec::new();
    for (k, (disk, content)) in case.files.iter().enumerate() {
        let path = format!("files/{run}-{k}.bin");
        let disk_id = (*disk < n_disks).then(|| ids[*disk]);
        file_disk::put(disk_id, &path, Bytes::from(content.clone()))
            .await
            .map_err(|e| e.to_string())?;
        files.push(insert_file(disk_id, &path, content.len(), user_id, folder_id).await);
    }
    let mut states = case.states.clone();
    for (i, s) in states.iter().enumerate() {
        set_health(ids[i], STATES[*s]).await;
    }

    let mut previous: Vec<Option<bool>> = vec![None; files.len()];
    let mut verify = async |states: &[usize], changed: Option<usize>, step: String| -> Result<(), String> {
        for (k, (disk, content)) in case.files.iter().enumerate() {
            let offline = *disk < n_disks && states[*disk] == 2;
            let served = read_result(&files[k], offline, content, &step).await?;
            if let (Some(changed), Some(before)) = (changed, previous[k])
                && *disk != changed
                && before != served
            {
                return Err(format!(
                    "{step}: file {k} on disk {disk} changed result after disk {changed} changed"
                ));
            }
            previous[k] = Some(served);
        }
        Ok(())
    };
    verify(&states, None, "initial".into()).await?;
    for (n, (disk, state)) in case.changes.iter().enumerate() {
        states[*disk] = *state;
        set_health(ids[*disk], STATES[*state]).await;
        verify(
            &states,
            Some(*disk),
            format!("change #{n} disk {disk} -> {}", STATES[*state]),
        )
        .await?;
    }
    Ok(())
}

// Feature: laranas-feature-proposals, Property 11: an offline disk blocks exactly its own files and doesn't affect other disks
// **Validates: Requirements 3.8**
#[test]
fn offline_disk_blocks_exactly_its_own_files() {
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
