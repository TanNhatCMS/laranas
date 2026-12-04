//! Property test: every lifecycle action is logged with actor, subject and
//! time (Requirement 12.3).
//!
//! Drives the real handlers (`folders/create|update|delete|restore`,
//! `upload/init|part|complete`, `file/update|delete|restore`,
//! `share-links/create`, `getfile`) against an in-process SQLite database
//! migrated with the application's migrations and a faked `local` disk.
//! Postgres is not used.
//!
//! Each case runs a random sequence of valid operations as one admin user and
//! tracks, for every successful operation, the `activity_log` entries it must
//! produce. Afterwards the log rows of that user must equal the expected list
//! in order: action, subject type and id, causer type and id, and a
//! `created_at` inside the time window of the case. Rejected or no-op requests
//! are not generated, so every request must answer 200.

use app::models::User;
use app::services::activity_log::{
    ACTION_CREATED, ACTION_DELETED, ACTION_DOWNLOADED, ACTION_MOVED, ACTION_RENAMED, ACTION_RESTORED, ACTION_SHARED,
    ActivityFilter, ActivityLogService, CAUSER_TYPE_USER, SUBJECT_TYPE_FILE, SUBJECT_TYPE_FOLDER,
};
use app::services::permissions;
use laravel::db;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone, Copy)]
enum Op {
    CreateFolder,
    CreateFile,
    RenameFolder(u8),
    RenameFile(u8),
    MoveFolder(u8),
    MoveFile(u8),
    DeleteFolder(u8),
    DeleteFile(u8),
    RestoreFolder(u8),
    RestoreFile(u8),
    ShareFolder(u8),
    ShareFile(u8),
    DownloadFile(u8),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        Just(Op::CreateFolder),
        Just(Op::CreateFile),
        any::<u8>().prop_map(Op::RenameFolder),
        any::<u8>().prop_map(Op::RenameFile),
        any::<u8>().prop_map(Op::MoveFolder),
        any::<u8>().prop_map(Op::MoveFile),
        any::<u8>().prop_map(Op::DeleteFolder),
        any::<u8>().prop_map(Op::DeleteFile),
        any::<u8>().prop_map(Op::RestoreFolder),
        any::<u8>().prop_map(Op::RestoreFile),
        any::<u8>().prop_map(Op::ShareFolder),
        any::<u8>().prop_map(Op::ShareFile),
        any::<u8>().prop_map(Op::DownloadFile),
    ]
}

fn cases() -> Vec<Vec<Op>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = proptest::collection::vec(op(), 1..=10);
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/activity-logging");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "activity-logging-test-secret-0123456789"),
        ])
        .create()
}

async fn insert_admin() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Log', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id");
    permissions::assign_role(id, "admin").await?;
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_root(name: &str) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id");
    app::models::Folder::find_alive(id)
        .await?
        .expect("folder")
        .init_authored_folder()
        .await?;
    Ok(id)
}

#[derive(Debug, Clone)]
struct Item {
    id: i64,
    name: String,
    parent: i64,
    alive: bool,
    /// Storage path (files only).
    path: String,
}

#[derive(Debug, Clone, PartialEq)]
struct Expected {
    action: &'static str,
    subject_type: &'static str,
    subject_id: i64,
}

async fn post(
    app: &Application,
    uri: &str,
    actor: &User,
    body: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let response = app.post(uri).acting_as(actor).json(body).await;
    let status = response.status().as_u16();
    let json: serde_json::Value = response.json();
    if status != 200 {
        return Err(format!("{uri}: status {status} ({json})"));
    }
    Ok(json)
}

/// Picks the `n`-th (modulo) index among items matching `pred`.
fn pick(items: &[Item], n: u8, pred: impl Fn(&Item) -> bool) -> Option<usize> {
    let candidates: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| pred(i))
        .map(|(k, _)| k)
        .collect();
    if candidates.is_empty() {
        None
    } else {
        Some(candidates[n as usize % candidates.len()])
    }
}

async fn run_ops(app: &Application, actor: &User, ops: &[Op], roots: [i64; 2]) -> Result<Vec<Expected>, String> {
    let mut folders: Vec<Item> = Vec::new();
    let mut files: Vec<Item> = Vec::new();
    let mut expected: Vec<Expected> = Vec::new();
    let mut counter = 0u32;
    let mut fresh = |prefix: &str| {
        counter += 1;
        format!("{prefix}-{counter}-{}", uuid::Uuid::new_v4().simple())
    };
    let other = |parent: i64| if parent == roots[0] { roots[1] } else { roots[0] };

    for op in ops {
        match *op {
            Op::CreateFolder => {
                let name = fresh("dir");
                let json = post(
                    app,
                    "/api/v1/folders/create",
                    actor,
                    serde_json::json!({ "id": roots[0], "name": name }),
                )
                .await?;
                let id = json["data"]["folder"]["id"].as_i64().ok_or("folder id missing")?;
                folders.push(Item {
                    id,
                    name,
                    parent: roots[0],
                    alive: true,
                    path: String::new(),
                });
                expected.push(Expected {
                    action: ACTION_CREATED,
                    subject_type: SUBJECT_TYPE_FOLDER,
                    subject_id: id,
                });
            }
            Op::CreateFile => {
                let name = fresh("file");
                let init = post(
                    app,
                    "/api/v1/upload/init",
                    actor,
                    serde_json::json!({ "folder_id": roots[0], "file_name": name, "size": 1 }),
                )
                .await?;
                let session = init["data"]["session_id"].as_i64().ok_or("session id missing")?;
                let part = app
                    .post(&format!("/api/v1/upload/part?session_id={session}&index=0"))
                    .acting_as(actor)
                    .header("content-type", "application/octet-stream")
                    .body("x")
                    .await;
                if part.status().as_u16() != 200 {
                    return Err(format!("part: status {}", part.status().as_u16()));
                }
                let done = post(
                    app,
                    "/api/v1/upload/complete",
                    actor,
                    serde_json::json!({ "session_id": session }),
                )
                .await?;
                let id = done["data"]["file"]["id"].as_i64().ok_or("file id missing")?;
                let path = db::query!("SELECT path FROM files WHERE id = {id}")
                    .scalar::<String>()
                    .await
                    .map_err(|e| format!("{e:?}"))?
                    .ok_or("file path missing")?;
                files.push(Item {
                    id,
                    name,
                    parent: roots[0],
                    alive: true,
                    path,
                });
                expected.push(Expected {
                    action: ACTION_CREATED,
                    subject_type: SUBJECT_TYPE_FILE,
                    subject_id: id,
                });
            }
            Op::RenameFolder(n) => {
                let Some(k) = pick(&folders, n, |i| i.alive) else {
                    continue;
                };
                let name = fresh("dir");
                post(
                    app,
                    "/api/v1/folders/update",
                    actor,
                    serde_json::json!({ "id": folders[k].id, "name": name }),
                )
                .await?;
                folders[k].name = name;
                expected.push(Expected {
                    action: ACTION_RENAMED,
                    subject_type: SUBJECT_TYPE_FOLDER,
                    subject_id: folders[k].id,
                });
            }
            Op::RenameFile(n) => {
                let Some(k) = pick(&files, n, |i| i.alive) else {
                    continue;
                };
                let name = fresh("file");
                post(
                    app,
                    "/api/v1/file/update",
                    actor,
                    serde_json::json!({ "id": files[k].id, "name": name }),
                )
                .await?;
                files[k].name = name;
                expected.push(Expected {
                    action: ACTION_RENAMED,
                    subject_type: SUBJECT_TYPE_FILE,
                    subject_id: files[k].id,
                });
            }
            Op::MoveFolder(n) => {
                let Some(k) = pick(&folders, n, |i| i.alive) else {
                    continue;
                };
                let target = other(folders[k].parent);
                post(
                    app,
                    "/api/v1/folders/update",
                    actor,
                    serde_json::json!({ "id": folders[k].id, "name": folders[k].name, "folder_id": target }),
                )
                .await?;
                folders[k].parent = target;
                expected.push(Expected {
                    action: ACTION_MOVED,
                    subject_type: SUBJECT_TYPE_FOLDER,
                    subject_id: folders[k].id,
                });
            }
            Op::MoveFile(n) => {
                let Some(k) = pick(&files, n, |i| i.alive) else {
                    continue;
                };
                let target = other(files[k].parent);
                post(
                    app,
                    "/api/v1/file/update",
                    actor,
                    serde_json::json!({ "id": files[k].id, "name": files[k].name, "folder_id": target }),
                )
                .await?;
                files[k].parent = target;
                expected.push(Expected {
                    action: ACTION_MOVED,
                    subject_type: SUBJECT_TYPE_FILE,
                    subject_id: files[k].id,
                });
            }
            Op::DeleteFolder(n) => {
                let Some(k) = pick(&folders, n, |i| i.alive) else {
                    continue;
                };
                post(
                    app,
                    "/api/v1/folders/delete",
                    actor,
                    serde_json::json!({ "id": folders[k].id }),
                )
                .await?;
                folders[k].alive = false;
                expected.push(Expected {
                    action: ACTION_DELETED,
                    subject_type: SUBJECT_TYPE_FOLDER,
                    subject_id: folders[k].id,
                });
            }
            Op::DeleteFile(n) => {
                let Some(k) = pick(&files, n, |i| i.alive) else {
                    continue;
                };
                post(
                    app,
                    "/api/v1/file/delete",
                    actor,
                    serde_json::json!({ "id": files[k].id }),
                )
                .await?;
                files[k].alive = false;
                expected.push(Expected {
                    action: ACTION_DELETED,
                    subject_type: SUBJECT_TYPE_FILE,
                    subject_id: files[k].id,
                });
            }
            Op::RestoreFolder(n) => {
                let Some(k) = pick(&folders, n, |i| !i.alive) else {
                    continue;
                };
                post(
                    app,
                    "/api/v1/folders/restore",
                    actor,
                    serde_json::json!({ "id": folders[k].id }),
                )
                .await?;
                folders[k].alive = true;
                expected.push(Expected {
                    action: ACTION_RESTORED,
                    subject_type: SUBJECT_TYPE_FOLDER,
                    subject_id: folders[k].id,
                });
            }
            Op::RestoreFile(n) => {
                let Some(k) = pick(&files, n, |i| !i.alive) else {
                    continue;
                };
                post(
                    app,
                    "/api/v1/file/restore",
                    actor,
                    serde_json::json!({ "id": files[k].id }),
                )
                .await?;
                files[k].alive = true;
                expected.push(Expected {
                    action: ACTION_RESTORED,
                    subject_type: SUBJECT_TYPE_FILE,
                    subject_id: files[k].id,
                });
            }
            Op::ShareFolder(n) => {
                let Some(k) = pick(&folders, n, |i| i.alive) else {
                    continue;
                };
                post(
                    app,
                    "/api/v1/share-links/create",
                    actor,
                    serde_json::json!({ "shareable_type": "folder", "shareable_id": folders[k].id, "role": "viewer" }),
                )
                .await?;
                expected.push(Expected {
                    action: ACTION_SHARED,
                    subject_type: SUBJECT_TYPE_FOLDER,
                    subject_id: folders[k].id,
                });
            }
            Op::ShareFile(n) => {
                let Some(k) = pick(&files, n, |i| i.alive) else {
                    continue;
                };
                post(
                    app,
                    "/api/v1/share-links/create",
                    actor,
                    serde_json::json!({ "shareable_type": "file", "shareable_id": files[k].id, "role": "viewer" }),
                )
                .await?;
                expected.push(Expected {
                    action: ACTION_SHARED,
                    subject_type: SUBJECT_TYPE_FILE,
                    subject_id: files[k].id,
                });
            }
            Op::DownloadFile(n) => {
                let Some(k) = pick(&files, n, |i| i.alive) else {
                    continue;
                };
                let json = post(
                    app,
                    "/api/v1/getfile",
                    actor,
                    serde_json::json!({ "path": files[k].path }),
                )
                .await?;
                if json["success"] != serde_json::json!(true) {
                    return Err(format!("getfile did not succeed: {json}"));
                }
                expected.push(Expected {
                    action: ACTION_DOWNLOADED,
                    subject_type: SUBJECT_TYPE_FILE,
                    subject_id: files[k].id,
                });
            }
        }
    }
    Ok(expected)
}

async fn check_case(app: &Application, ops: &[Op]) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let actor = insert_admin().await.map_err(e)?;
    let roots = [
        insert_root(&format!("root-a-{}", uuid::Uuid::new_v4()))
            .await
            .map_err(e)?,
        insert_root(&format!("root-b-{}", uuid::Uuid::new_v4()))
            .await
            .map_err(e)?,
    ];

    let before: Timestamp = laravel::now().into();
    let expected = run_ops(app, &actor, ops, roots).await?;
    let after: Timestamp = laravel::now().into();

    let filter = ActivityFilter {
        actor_id: Some(actor.id),
        ..ActivityFilter::default()
    };
    let page = ActivityLogService::query(&filter, 1, 200).await.map_err(e)?;
    // Newest first -> chronological.
    let mut entries = page.entries;
    entries.reverse();

    if entries.len() != expected.len() {
        let got: Vec<_> = entries
            .iter()
            .map(|x| (&x.action, &x.subject_type, &x.subject_id))
            .collect();
        return Err(format!(
            "{} log rows, expected {}\n got: {got:?}\n expected: {expected:?}",
            entries.len(),
            expected.len()
        ));
    }
    let actor_id = actor.id.to_string();
    let causer_types = db::query!("SELECT causer_type FROM activity_log WHERE causer_id = {actor_id} ORDER BY id")
        .select()
        .await
        .map_err(|e| format!("{e:?}"))?;
    if causer_types.len() != expected.len() {
        return Err("causer_type row count differs".into());
    }
    for (n, (entry, want)) in entries.iter().zip(&expected).enumerate() {
        if entry.action != want.action {
            return Err(format!(
                "entry {n}: action {:?}, expected {:?}",
                entry.action, want.action
            ));
        }
        if entry.subject_type.as_deref() != Some(want.subject_type) {
            return Err(format!(
                "entry {n}: subject_type {:?}, expected {}",
                entry.subject_type, want.subject_type
            ));
        }
        if entry.subject_id.as_deref() != Some(want.subject_id.to_string().as_str()) {
            return Err(format!(
                "entry {n}: subject_id {:?}, expected {}",
                entry.subject_id, want.subject_id
            ));
        }
        if entry.causer_id != Some(actor.id) {
            return Err(format!(
                "entry {n}: causer_id {:?}, expected {}",
                entry.causer_id, actor.id
            ));
        }
        let causer_type: Option<String> = causer_types[n].try_get("causer_type").map_err(|e| format!("{e:?}"))?;
        if causer_type.as_deref() != Some(CAUSER_TYPE_USER) {
            return Err(format!("entry {n}: causer_type {causer_type:?}"));
        }
        let at = entry.created_at.as_second();
        if at < before.as_second() - 1 || at > after.as_second() + 1 {
            return Err(format!(
                "entry {n}: created_at {at} outside [{}, {}]",
                before.as_second(),
                after.as_second()
            ));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 42: Every lifecycle action is logged with actor, subject and time
#[test]
fn every_lifecycle_action_is_logged_with_actor_subject_and_time() {
    let cases = cases();
    let app = application();
    let handle = app.clone();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let _disk = storage::fake("local").expect("fake local disk");
            for (n, c) in cases.iter().enumerate() {
                if let Err(message) = check_case(&handle, c).await {
                    panic!("case {n} failed: {message}\nops: {c:?}");
                }
            }
        }));
}
