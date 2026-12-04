//! Property test: folder upload creates missing subfolders and keeps the
//! `(name, folder_id)` uniqueness of files (Requirement 11.8).
//!
//! Runs the real handlers `POST /api/v1/upload/init`, `/upload/part` and
//! `/upload/complete` (with `relative_path`) against an in-process SQLite
//! database migrated with the application's migrations and a faked `local`
//! storage disk. Postgres is not used.
//!
//! Each case picks a root folder and a list of relative paths drawn from a
//! small alphabet, so paths share prefixes and may repeat. Every path is
//! uploaded (1 byte). Then:
//! - every init/part/complete answers 200;
//! - every subfolder named in the paths exists (alive) under the root, as a
//!   chain, and exactly one alive folder exists per `(name, parent)`;
//! - the number of folders created equals the number of distinct prefixes;
//! - every file sits in the folder its path names, and there is exactly one
//!   alive file per `(name, folder_id)`; the total equals the distinct paths;
//! - the pure `parse_relative_path` agrees with the path structure.

use std::collections::BTreeSet;

use app::models::{Folder, User};
use app::services::permissions;
use app::services::quota::QuotaService;
use app::services::upload_paths::parse_relative_path;
use laravel::db;
use laravel::storage;
use laravel::testing::prelude::*;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 100;

#[derive(Debug, Clone)]
struct Case {
    /// Each path is `folders... / file`.
    paths: Vec<(Vec<String>, String)>,
}

fn case() -> impl Strategy<Value = Case> {
    let folder = prop_oneof![Just("a"), Just("b"), Just("c")].prop_map(str::to_string);
    let file = prop_oneof![Just("f1.txt"), Just("f2.txt")].prop_map(str::to_string);
    prop::collection::vec((prop::collection::vec(folder, 0..4), file), 1..6).prop_map(|paths| Case { paths })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/folder-upload");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "folder-upload-test-secret-0123456789abcdef"),
        ])
        .create()
}

async fn insert_admin() -> laravel::Result<User> {
    let username = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('Folder', {username}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM users WHERE username = {username}")
        .scalar::<i64>()
        .await?
        .expect("user id");
    permissions::assign_role(id, "admin").await?;
    QuotaService::set_quota(id, 1_000_000_000).await?;
    Ok(User::find(id).await?.expect("user"))
}

async fn insert_root(name: &str) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO folders (name, created_at, updated_at) \
         VALUES ({name}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    let id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<i64>()
        .await?
        .expect("folder id");
    Folder::find_alive(id)
        .await?
        .expect("folder")
        .init_authored_folder()
        .await?;
    Ok(id)
}

async fn post(app: &Application, uri: &str, actor: &User, body: serde_json::Value) -> (u16, serde_json::Value) {
    let response = app.post(uri).acting_as(actor).json(body).await;
    (response.status().as_u16(), response.json())
}

async fn folder_total() -> Result<i64, String> {
    db::query!("SELECT COUNT(*) FROM folders")
        .scalar::<i64>()
        .await
        .map_err(|e| format!("{e:?}"))
        .map(|n| n.unwrap_or(0))
}

/// Alive child folder ids named `name` under `parent`.
async fn children(parent: i64, name: &str) -> Result<Vec<i64>, String> {
    let rows = db::query!("SELECT id FROM folders WHERE folder_id = {parent} AND name = {name} AND deleted_at IS NULL")
        .select()
        .await
        .map_err(|e| format!("{e:?}"))?;
    rows.iter()
        .map(|row| row.try_get::<i64>("id").map_err(|e| format!("{e:?}")))
        .collect()
}

async fn alive_files(folder: i64, name: &str) -> Result<i64, String> {
    db::query!("SELECT COUNT(*) FROM files WHERE folder_id = {folder} AND name = {name} AND deleted_at IS NULL")
        .scalar::<i64>()
        .await
        .map_err(|e| format!("{e:?}"))
        .map(|n| n.unwrap_or(0))
}

async fn alive_files_in(folder: i64) -> Result<i64, String> {
    db::query!("SELECT COUNT(*) FROM files WHERE folder_id = {folder} AND deleted_at IS NULL")
        .scalar::<i64>()
        .await
        .map_err(|e| format!("{e:?}"))
        .map(|n| n.unwrap_or(0))
}

async fn check_case(app: &Application, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let admin = insert_admin().await.map_err(e)?;
    let root = insert_root(&format!("root-{}", uuid::Uuid::new_v4()))
        .await
        .map_err(e)?;
    let before = folder_total().await?;

    let mut prefixes: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut distinct: BTreeSet<(Vec<String>, String)> = BTreeSet::new();
    for (folders, file) in &c.paths {
        let relative = folders
            .iter()
            .cloned()
            .chain([file.clone()])
            .collect::<Vec<_>>()
            .join("/");
        let parsed = parse_relative_path(&relative).map_err(|m| format!("parse {relative:?}: {m}"))?;
        if &parsed.folders != folders || &parsed.file_name != file {
            return Err(format!("parse_relative_path({relative:?}) = {parsed:?}"));
        }
        for n in 1..=folders.len() {
            prefixes.insert(folders[..n].to_vec());
        }
        distinct.insert((folders.clone(), file.clone()));

        let (status, json) = post(
            app,
            "/api/v1/upload/init",
            &admin,
            serde_json::json!({ "folder_id": root, "relative_path": relative, "size": 1 }),
        )
        .await;
        if status != 200 {
            return Err(format!("init {relative:?}: status {status} ({json})"));
        }
        let session = json["data"]["session_id"].as_i64().ok_or("missing session_id")?;
        let part = app
            .post(&format!("/api/v1/upload/part?session_id={session}&index=0"))
            .acting_as(&admin)
            .header("content-type", "application/octet-stream")
            .body("x")
            .await;
        if part.status().as_u16() != 200 {
            return Err(format!(
                "part {relative:?}: status {} ({})",
                part.status().as_u16(),
                part.json()
            ));
        }
        let (status, json) = post(
            app,
            "/api/v1/upload/complete",
            &admin,
            serde_json::json!({ "session_id": session }),
        )
        .await;
        if status != 200 {
            return Err(format!("complete {relative:?}: status {status} ({json})"));
        }
    }

    // Every subfolder exists exactly once; folders created == distinct prefixes.
    let created = folder_total().await? - before;
    if created != prefixes.len() as i64 {
        return Err(format!("created {created} folders, expected {}", prefixes.len()));
    }
    let mut ids: std::collections::BTreeMap<Vec<String>, i64> = std::collections::BTreeMap::new();
    ids.insert(Vec::new(), root);
    for prefix in &prefixes {
        let parent = ids[&prefix[..prefix.len() - 1].to_vec()];
        let found = children(parent, prefix.last().expect("non-empty")).await?;
        if found.len() != 1 {
            return Err(format!("prefix {prefix:?}: {} alive folders, expected 1", found.len()));
        }
        ids.insert(prefix.clone(), found[0]);
    }

    // Files: one alive file per (name, folder) and in the right folder.
    let mut expected_per_folder: std::collections::BTreeMap<Vec<String>, i64> = std::collections::BTreeMap::new();
    for (folders, file) in &distinct {
        let folder = ids[folders];
        let n = alive_files(folder, file).await?;
        if n != 1 {
            return Err(format!("{folders:?}/{file}: {n} alive files, expected 1"));
        }
        *expected_per_folder.entry(folders.clone()).or_default() += 1;
    }
    for (folders, want) in expected_per_folder {
        let got = alive_files_in(ids[&folders]).await?;
        if got != want {
            return Err(format!("{folders:?}: {got} files, expected {want}"));
        }
    }
    Ok(())
}

// Feature: laranas-drive-parity, Property 39: Folder upload creates missing subfolders and preserves uniqueness
#[test]
fn folder_upload_creates_missing_subfolders_and_preserves_uniqueness() {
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
                    panic!("case {n} failed: {message}\ncase: {c:#?}");
                }
            }
        }));
}
